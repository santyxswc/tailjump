/*
 * @file tracer.c
 * @brief Runs one program under ptrace and reports its initial stack, its
 *        system calls, and its state at the first instruction of the program
 *        that it unpacks.
 * @details Usage: tracer PROGRAM ENTRY LOW SPAN [ARGUMENT...]. The program
 *          receives its path, the arguments and the environment of the tracer.
 *          ENTRY is the entry point in the headers of the original program, or
 *          0 to run to the end. SPAN is 0 if ENTRY is an address. If not, the
 *          program is position independent: LOW is its lowest page and SPAN its
 *          size, and it goes where the first mmap of anonymous memory or munmap
 *          with that size says. Numbers are hexadecimal.
 *          The output has a record in each line, with the fields separated by
 *          spaces:
 *            randomize 0|1
 *            start REGISTERS          at the first instruction
 *            kernel START END         where [vvar] and [vdso] are together
 *            stack ADDRESS BYTES      from RSP to the end
 *            call NUMBER RIP A1..A6 TEXT  TEXT is the string of the call, or -
 *            result VALUE TEXT
 *            signal NUMBER RIP
 *            entry REGISTERS          at ENTRY; it is the last instruction
 *            area START END FLAGS PAGE:HASH...    the memory at that moment;
 *                                     the pages that are zero are not there
 *            exit CODE | killed SIGNAL
 *          REGISTERS are RIP, the 16 general ones in the order of their
 *          numbers, and RFLAGS. The exit status is 3 when tracing is not
 *          possible and 2 on any other error.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */
#define _GNU_SOURCE
#include <fcntl.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/personality.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

enum { FAILED = 2, CANNOT_TRACE = 3, PAGE = 4096 };

/** @brief End of the stack without address randomization. */
static const uint64_t STACK_END = 0x7ffffffff000;

/** @brief The FNV-1a hash of nothing. */
static const uint64_t HASH_START = 0xcbf29ce484222325;

/** @brief The traced process. */
static pid_t pid;
/** @brief Its memory. */
static int memory = -1;

/**
 * @brief Ends the tracer, and the process with it.
 * @param what What failed.
 * @return Never returns.
 */
static _Noreturn void fail(const char *what) {
    perror(what);
    exit(FAILED);
}

/**
 * @brief Adds bytes to an FNV-1a hash.
 * @param hash The hash so far.
 * @param bytes The bytes.
 * @param size How many.
 * @return The new hash.
 */
static uint64_t add(uint64_t hash, const unsigned char *bytes, size_t size) {
    for (size_t i = 0; i < size; i++)
        hash = (hash ^ bytes[i]) * 0x100000001b3;
    return hash;
}

/**
 * @brief Prints the hash of a range of memory.
 * @param start First address.
 * @param end First address after it.
 */
static void print_hash(uint64_t start, uint64_t end) {
    static unsigned char page[PAGE];
    uint64_t hash = HASH_START;
    while (start < end) {
        size_t size = end - start < PAGE ? end - start : PAGE;
        ssize_t got = pread(memory, page, size, (off_t)start);
        if (got <= 0) {
            printf(" unreadable");
            return;
        }
        hash = add(hash, page, (size_t)got);
        start += (uint64_t)got;
    }
    printf(" #%016llx", (unsigned long long)hash);
}

/**
 * @brief Prints the hash of each page of a range that is not all zeros.
 * @param start First address.
 * @param end First address after it.
 */
static void print_pages(uint64_t start, uint64_t end) {
    static unsigned char page[PAGE];
    static const unsigned char zeros[PAGE];
    for (; start < end; start += PAGE) {
        /* What is past the end of a file cannot be read. */
        if (pread(memory, page, PAGE, (off_t)start) == PAGE && memcmp(page, zeros, PAGE))
            printf(" %llx:%016llx", (unsigned long long)start,
                   (unsigned long long)add(HASH_START, page, PAGE));
    }
}

/**
 * @brief Prints bytes of the memory in hexadecimal.
 * @param address First address.
 * @param size Most bytes to print.
 * @param text Whether a zero byte ends them.
 */
static void print_bytes(uint64_t address, uint64_t size, int text) {
    putchar(' ');
    if (size == 0 || (text && size == 1))
        putchar('.');
    for (uint64_t i = 0; i < size; i++) {
        unsigned char byte;
        if (pread(memory, &byte, 1, (off_t)(address + i)) != 1)
            break;
        if (text && byte == 0) {
            if (i == 0)
                putchar('.');
            break;
        }
        printf("%02x", byte);
    }
}

/**
 * @brief Prints the registers.
 * @param name Name of the record.
 * @param r The registers.
 */
static void print_registers(const char *name, const struct user_regs_struct *r) {
    printf("%s %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx %llx\n",
           name, r->rip, r->rax, r->rcx, r->rdx, r->rbx, r->rsp, r->rbp, r->rsi, r->rdi, r->r8,
           r->r9, r->r10, r->r11, r->r12, r->r13, r->r14, r->r15, r->eflags);
}

/**
 * @brief Reads the map of the process.
 * @param all Whether to print every area with its hash, or only where the
 *        kernel put its own.
 */
static void print_map(int all) {
    char path[64], line[8192];
    snprintf(path, sizeof path, "/proc/%d/maps", pid);
    FILE *map = fopen(path, "re");
    if (!map)
        fail(path);
    uint64_t first = 0, last = 0;
    while (fgets(line, sizeof line, map)) {
        unsigned long long start, end;
        char flags[5];
        if (sscanf(line, "%llx-%llx %4s", &start, &end, flags) != 3)
            fail("maps");
        if (strstr(line, "[vvar") || strstr(line, "[vdso]")) {
            first = first ? first : start;
            last = end;
        } else if (all && !strstr(line, "[vsyscall]") && !strstr(line, "[stack]")) {
            printf("area %llx %llx %s", start, end, flags);
            print_pages(start, end);
            putchar('\n');
        }
    }
    fclose(map);
    if (!all)
        printf("kernel %llx %llx\n", (unsigned long long)first, (unsigned long long)last);
}

/**
 * @brief Sets the hardware breakpoint. The memory does not need to exist yet.
 * @param address Where to stop before executing.
 */
static void stop_at(uint64_t address) {
    if (ptrace(PTRACE_POKEUSER, pid, offsetof(struct user, u_debugreg[0]), address) != 0 ||
        ptrace(PTRACE_POKEUSER, pid, offsetof(struct user, u_debugreg[7]), 1) != 0)
        fail("breakpoint");
}

/**
 * @brief The process: waits for the tracer and becomes the program.
 * @param argv The program and its arguments.
 * @return Never returns.
 */
static _Noreturn void child(char **argv) {
    extern char **environ;
    if (ptrace(PTRACE_TRACEME, 0, 0, 0) != 0)
        _exit(CANNOT_TRACE);
    raise(SIGSTOP);
    int null = open("/dev/null", O_RDWR | O_CLOEXEC);
    if (dup2(null, 0) < 0 || dup2(null, 1) < 0 || dup2(null, 2) < 0)
        _exit(126);
    /* Exactly 1 byte: with 0 the kernel can still start a collector. */
    struct rlimit core = {1, 1};
    if (setrlimit(RLIMIT_CORE, &core) != 0)
        _exit(126);
    alarm(20);
    execve(argv[0], argv, environ);
    _exit(127);
}

/**
 * @brief Prints a system call that is about to be made.
 * @param r The registers.
 */
static void print_call(const struct user_regs_struct *r) {
    printf("call %lld %llx %llx %llx %llx %llx %llx %llx", (long long)r->orig_rax, r->rip, r->rdi,
           r->rsi, r->rdx, r->r10, r->r8, r->r9);
    switch (r->orig_rax) {
    case SYS_open:
    case SYS_readlink:
    case SYS_memfd_create:
        print_bytes(r->rdi, PAGE, 1);
        break;
    case SYS_openat:
    case SYS_readlinkat:
        print_bytes(r->rsi, PAGE, 1);
        break;
    case SYS_write:
        print_hash(r->rsi, r->rsi + r->rdx);
        break;
    default:
        printf(" -");
    }
    putchar('\n');
}

/**
 * @brief Prints what a system call returned.
 * @param call The registers before it.
 * @param result The value of RAX after it.
 */
static void print_result(const struct user_regs_struct *call, uint64_t result) {
    printf("result %llx", (unsigned long long)result);
    int failed = result > (uint64_t)-4096;
    if (!failed && call->orig_rax == SYS_readlink)
        print_bytes(call->rsi, result, 0);
    else if (!failed && (call->orig_rax == SYS_read || call->orig_rax == SYS_pread64))
        print_hash(call->rsi, call->rsi + result);
    else
        printf(" -");
    putchar('\n');
}

/**
 * @brief Rounds a size up to pages.
 * @param size The size.
 * @return The rounded size.
 */
static uint64_t pages(uint64_t size) {
    return (size + PAGE - 1) & ~(uint64_t)(PAGE - 1);
}

/**
 * @brief Follows the process from its exec to its end or to the entry point.
 * @param entry Entry point of the original program, or 0.
 * @param low Its lowest page.
 * @param span Its size if it is position independent, or 0.
 */
static void follow(uint64_t entry, uint64_t low, uint64_t span) {
    struct user_regs_struct registers, call = {0};
    int status, started = 0, inside = 0;
    if (ptrace(PTRACE_CONT, pid, 0, 0) != 0)
        fail("ptrace");
    for (;;) {
        if (waitpid(pid, &status, 0) != pid)
            fail("waitpid");
        if (WIFEXITED(status)) {
            printf("exit %d\n", WEXITSTATUS(status));
            return;
        }
        if (WIFSIGNALED(status)) {
            printf("killed %d\n", WTERMSIG(status));
            return;
        }
        if (ptrace(PTRACE_GETREGS, pid, 0, &registers) != 0)
            continue; /* It is gone, and the next wait says how. */
        int signal = WSTOPSIG(status);
        if (status >> 8 == (SIGTRAP | (PTRACE_EVENT_EXEC << 8))) {
            char path[64];
            snprintf(path, sizeof path, "/proc/%d/mem", pid);
            memory = open(path, O_RDONLY | O_CLOEXEC);
            if (memory < 0)
                fail(path);
            print_registers("start", &registers);
            print_map(0);
            printf("stack %llx", registers.rsp);
            print_bytes(registers.rsp, STACK_END - registers.rsp, 0);
            putchar('\n');
            if (entry && !span)
                stop_at(entry);
            started = 1;
            /* The exec is a system call that has not returned yet. */
            inside = 1;
            call.orig_rax = SYS_execve;
            signal = 0;
        } else if (signal == (SIGTRAP | 0x80)) {
            if (inside && call.orig_rax != SYS_execve)
                print_result(&call, registers.rax);
            /* It reserves the place or, UPX 5.0.0, frees it. */
            uint64_t base = 0;
            if (inside && call.orig_rax == SYS_mmap && (call.r10 & MAP_ANONYMOUS))
                base = registers.rax;
            else if (inside && call.orig_rax == SYS_munmap)
                base = call.rdi;
            if (span && base && base < STACK_END && pages(call.rsi) == pages(span)) {
                stop_at(base - low + entry);
                span = 0;
            }
            inside = !inside;
            if (inside) {
                call = registers;
                print_call(&call);
            }
            signal = 0;
        } else if (signal == SIGTRAP && ptrace(PTRACE_PEEKUSER, pid, offsetof(struct user, u_debugreg[6]), 0) & 1) {
            print_registers("entry", &registers);
            printf("stack %llx", registers.rsp);
            print_bytes(registers.rsp, STACK_END - registers.rsp, 0);
            putchar('\n');
            print_map(1);
            return;
        } else {
            printf("signal %d %llx\n", signal, registers.rip);
        }
        if (ptrace(started ? PTRACE_SYSCALL : PTRACE_CONT, pid, 0, signal) != 0)
            continue;
    }
}

/**
 * @brief Reads the command line and runs the program.
 * @param argc Number of arguments.
 * @param argv The arguments.
 * @return 0, FAILED or CANNOT_TRACE.
 */
int main(int argc, char **argv) {
    if (argc < 5) {
        fprintf(stderr, "usage: tracer PROGRAM ENTRY LOW SPAN [ARGUMENT...]\n");
        return FAILED;
    }
    char *program = argv[1];
    uint64_t numbers[3];
    for (int i = 0; i < 3; i++)
        numbers[i] = strtoull(argv[i + 2], NULL, 16);
    /* What is left is the argument vector of the program. */
    argv[4] = program;

    struct rlimit stack;
    if (getrlimit(RLIMIT_STACK, &stack) != 0)
        fail("getrlimit");
    stack.rlim_cur = 8 << 20;
    if (setrlimit(RLIMIT_STACK, &stack) != 0)
        fail("setrlimit");
    printf("randomize %d\n", personality(ADDR_NO_RANDOMIZE) == -1);
    fflush(stdout);
    pid = fork();
    if (pid < 0)
        fail("fork");
    if (pid == 0)
        child(argv + 4);
    int status;
    if (waitpid(pid, &status, 0) != pid || !WIFSTOPPED(status) ||
        ptrace(PTRACE_SETOPTIONS, pid, 0,
               PTRACE_O_TRACEEXEC | PTRACE_O_EXITKILL | PTRACE_O_TRACESYSGOOD) != 0) {
        fprintf(stderr, "tracer: the child could not be traced\n");
        return CANNOT_TRACE;
    }
    follow(numbers[0], numbers[1], numbers[2]);
    return fflush(stdout) ? FAILED : 0;
}
