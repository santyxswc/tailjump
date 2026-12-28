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
 *          The program has no vDSO: its entry of the auxiliary vector is zero, so
 *          that every clock is a system call. Its input is empty, and its two
 *          outputs are pipes that the tracer reads.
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
/** @brief The ends of its outputs that are read here. */
static int outputs[2];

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
 * @brief Adds a range of memory to a hash.
 * @param[in,out] hash The hash.
 * @param start First address.
 * @param end First address after it.
 * @return Whether all of it can be read.
 */
static int add_range(uint64_t *hash, uint64_t start, uint64_t end) {
    static unsigned char page[PAGE];
    while (start < end) {
        size_t size = end - start < PAGE ? end - start : PAGE;
        ssize_t got = pread(memory, page, size, (off_t)start);
        if (got <= 0)
            return 0;
        *hash = add(*hash, page, (size_t)got);
        start += (uint64_t)got;
    }
    return 1;
}

/**
 * @brief Prints the hash of a range of memory.
 * @param start First address.
 * @param end First address after it.
 */
static void print_hash(uint64_t start, uint64_t end) {
    uint64_t hash = HASH_START;
    if (start <= end && add_range(&hash, start, end))
        printf(" #%016llx", (unsigned long long)hash);
    else
        printf(" unreadable");
}

/**
 * @brief Prints the hash of the buffers of readv or writev.
 * @param vector Address of the list.
 * @param count How many there are.
 * @param room The most bytes to look at.
 */
static void print_parts(uint64_t vector, uint64_t count, uint64_t room) {
    uint64_t hash = HASH_START;
    for (uint64_t i = 0; i < count && i < 1024; i++) {
        uint64_t part[2];
        if (pread(memory, part, sizeof part, (off_t)(vector + 16 * i)) != sizeof part) {
            printf(" unreadable");
            return;
        }
        uint64_t size = part[1] < room ? part[1] : room;
        room -= size;
        if (part[0] + size < part[0] || !add_range(&hash, part[0], part[0] + size)) {
            printf(" unreadable");
            return;
        }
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
 * @param streams Its input and its outputs.
 * @return Never returns.
 */
static _Noreturn void child(char **argv, const int *streams) {
    extern char **environ;
    if (ptrace(PTRACE_TRACEME, 0, 0, 0) != 0)
        _exit(CANNOT_TRACE);
    raise(SIGSTOP);
    if (dup2(streams[0], 0) < 0 || dup2(streams[1], 1) < 0 || dup2(streams[2], 2) < 0)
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
    case SYS_stat:
    case SYS_lstat:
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
    case SYS_writev:
        print_parts(r->rsi, r->rdx, UINT64_MAX);
        break;
    case SYS_connect:
        print_bytes(r->rsi, r->rdx < 128 ? r->rdx : 128, 0);
        break;
    case SYS_nanosleep:
        print_bytes(r->rdi, 16, 0);
        break;
    default:
        printf(" -");
    }
    putchar('\n');
}

/**
 * @brief Finds the structure that a system call fills.
 * @param call The registers before it.
 * @param[out] size Its size.
 * @return Its address, or 0 if there is none.
 */
static uint64_t structure(const struct user_regs_struct *call, uint64_t *size) {
    switch (call->orig_rax) {
    case SYS_stat:
    case SYS_fstat:
    case SYS_lstat:
        *size = 144;
        return call->rsi;
    case SYS_rt_sigaction:
        *size = 32;
        return call->rdx;
    case SYS_rt_sigprocmask:
        *size = 8;
        return call->rdx;
    case SYS_uname:
        *size = 390;
        return call->rdi;
    case SYS_gettimeofday:
        *size = 16;
        return call->rdi;
    case SYS_time:
        *size = 8;
        return call->rdi;
    case SYS_getrlimit:
    case SYS_clock_gettime:
        *size = 16;
        return call->rsi;
    case SYS_prlimit64:
        *size = 16;
        return call->r10;
    case SYS_arch_prctl:
        *size = 8;
        return call->rdi == 0x1003 || call->rdi == 0x1004 ? call->rsi : 0;
    default:
        return 0;
    }
}

/**
 * @brief Prints what a system call returned.
 * @param call The registers before it.
 * @param result The value of RAX after it.
 */
static void print_result(const struct user_regs_struct *call, uint64_t result) {
    printf("result %llx", (unsigned long long)result);
    int failed = result > (uint64_t)-4096;
    uint64_t size, address = structure(call, &size);
    if (!failed && address)
        print_bytes(address, size, 0);
    else if (!failed && call->orig_rax == SYS_readlink)
        print_bytes(call->rsi, result, 0);
    else if (!failed && call->orig_rax == SYS_getrandom)
        print_bytes(call->rdi, result, 0);
    else if (!failed && call->orig_rax == SYS_readv)
        print_parts(call->rsi, call->rdx, result);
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
 * @brief Takes the vDSO away from the program: writes a zero in AT_SYSINFO_EHDR.
 * @param stack Address of the number of arguments.
 */
static void hide_vdso(uint64_t stack) {
    uint64_t word[2], zero = 0;
    if (pread(memory, word, 8, (off_t)stack) != 8)
        fail("stack");
    /* The arguments and their zero, and then the environment and its own. */
    stack += 8 * (word[0] + 2);
    do {
        if (pread(memory, word, 8, (off_t)stack) != 8)
            fail("stack");
        stack += 8;
    } while (word[0]);
    for (;; stack += 16) {
        if (pread(memory, word, 16, (off_t)stack) != 16)
            fail("stack");
        if (word[0] == 0)
            return;
        if (word[0] == 33 && pwrite(memory, &zero, 8, (off_t)(stack + 8)) != 8)
            fail("stack");
    }
}

/**
 * @brief Throws away what the program has written, so that it never waits.
 */
static void drain(void) {
    static char bytes[1 << 16];
    for (int i = 0; i < 2; i++)
        while (read(outputs[i], bytes, sizeof bytes) > 0)
            continue;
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
        drain();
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
            memory = open(path, O_RDWR | O_CLOEXEC);
            if (memory < 0)
                fail(path);
            hide_vdso(registers.rsp);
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
    int input[2], pipes[2][2];
    if (pipe2(input, O_CLOEXEC) != 0)
        fail("pipe2");
    for (int i = 0; i < 2; i++) {
        if (pipe2(pipes[i], O_CLOEXEC) != 0 || fcntl(pipes[i][0], F_SETFL, O_NONBLOCK) != 0)
            fail("pipe2");
        /* More than what a sample writes at once. */
        fcntl(pipes[i][1], F_SETPIPE_SZ, 1 << 20);
        outputs[i] = pipes[i][0];
    }
    close(input[1]);
    const int streams[3] = {input[0], pipes[0][1], pipes[1][1]};
    printf("randomize %d\n", personality(ADDR_NO_RANDOMIZE) == -1);
    fflush(stdout);
    pid = fork();
    if (pid < 0)
        fail("fork");
    if (pid == 0)
        child(argv + 4, streams);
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
