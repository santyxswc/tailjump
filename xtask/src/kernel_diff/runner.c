/*
 * @file runner.c
 * @brief Runs files with execve under ptrace and reports how the kernel treated
 *        each one.
 * @details Usage: runner run|stop|hold FILE... With "stop" a process is killed
 *          as soon as its exec completes, so none of its instructions runs.
 *          Each file gives one line: name, "exec=0" or "exec=1", and "errno:N",
 *          "sig:N" or "exit:N", separated by tabs. "hold" is "stop" with a
 *          pause: once the exec completes it prints a line with the name, "pid"
 *          and "rip" and waits for a byte on the standard input before the
 *          process is killed. Its first line is "randomize=0" if it could
 *          disable address randomization and "randomize=1" if not. The exit
 *          status is 3 when tracing is not possible and 2 on any other error.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/personality.h>
#include <sys/ptrace.h>
#include <sys/resource.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

enum { FAILED = 2, CANNOT_TRACE = 3 };

/** What happens to a process whose exec completes. */
enum mode { RUN, STOP, HOLD };

/**
 * @brief The traced child: stops for the parent, then calls execve.
 * @param path File to execute.
 * @param report Pipe that receives errno if execve returns.
 * @param null Descriptor of /dev/null, which becomes the standard streams.
 * @return Never returns.
 */
static void child(char *path, int report, int null) {
    if (ptrace(PTRACE_TRACEME, 0, 0, 0) != 0)
        _exit(CANNOT_TRACE);
    raise(SIGSTOP);
    /* The executed file must not write into the report of the runner. */
    if (dup2(null, 0) < 0 || dup2(null, 1) < 0 || dup2(null, 2) < 0)
        _exit(126);
    /* If core_pattern is a pipe, the kernel starts the collector of the host
     * even with a limit of 0. A limit of exactly 1 byte is what prevents it. */
    struct rlimit core = {1, 1};
    if (setrlimit(RLIMIT_CORE, &core) != 0)
        _exit(126);
    alarm(1); /* survives execve: ends a program that loops */
    char *argv[] = {path, NULL};
    char *envp[] = {NULL};
    execve(path, argv, envp);
    int error = errno;
    if (write(report, &error, sizeof error) != (ssize_t)sizeof error)
        _exit(126);
    _exit(127);
}

/**
 * @brief Prints where a stopped process is and waits for a byte.
 * @param path Name for the line.
 * @param pid The process, stopped after its exec.
 * @return 0 or FAILED.
 */
static int hold(const char *path, pid_t pid) {
    struct user_regs_struct registers;
    if (ptrace(PTRACE_GETREGS, pid, 0, &registers) != 0)
        return FAILED;
    printf("%s\tpid:%d\trip:%llu\n", path, pid, registers.rip);
    return fflush(stdout) || getchar() == EOF ? FAILED : 0;
}

/**
 * @brief Executes one file and prints its line.
 * @param path File to execute.
 * @param mode What to do once the exec completes.
 * @param null Descriptor of /dev/null.
 * @return 0, FAILED or CANNOT_TRACE.
 */
static int run_one(char *path, enum mode mode, int null) {
    int report[2];
    if (pipe2(report, O_CLOEXEC))
        return FAILED;
    pid_t pid = fork();
    if (pid < 0)
        return FAILED;
    if (pid == 0)
        child(path, report[1], null);
    close(report[1]);
    int status = 0, completed = 0;
    if (waitpid(pid, &status, 0) != pid || !WIFSTOPPED(status)) {
        fprintf(stderr, "runner: the child could not be traced\n");
        return CANNOT_TRACE;
    }
    if (ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACEEXEC | PTRACE_O_EXITKILL) != 0 ||
        ptrace(PTRACE_CONT, pid, 0, 0) != 0) {
        perror("runner: ptrace");
        kill(pid, SIGKILL);
        waitpid(pid, &status, 0);
        return CANNOT_TRACE;
    }
    for (;;) {
        if (waitpid(pid, &status, 0) != pid)
            return FAILED;
        if (!WIFSTOPPED(status))
            break;
        /* A failure here means that the process is gone: the next wait says how. */
        if (status >> 8 == (SIGTRAP | (PTRACE_EVENT_EXEC << 8))) {
            completed = 1;
            /* If this program ends, PTRACE_O_EXITKILL kills the process. */
            if (mode == HOLD && hold(path, pid) != 0)
                return FAILED;
            if (mode == RUN)
                ptrace(PTRACE_CONT, pid, 0, 0);
            else
                kill(pid, SIGKILL);
        } else {
            ptrace(PTRACE_CONT, pid, 0, WSTOPSIG(status));
        }
    }
    int error = 0;
    ssize_t length = read(report[0], &error, sizeof error);
    close(report[0]);
    if (length == (ssize_t)sizeof error)
        printf("%s\texec=0\terrno:%d\n", path, error);
    else if (WIFSIGNALED(status))
        printf("%s\texec=%d\tsig:%d\n", path, completed, WTERMSIG(status));
    else
        printf("%s\texec=%d\texit:%d\n", path, completed, WEXITSTATUS(status));
    return fflush(stdout) ? FAILED : 0;
}

/**
 * @brief Runs every file named on the command line.
 * @param argc Number of arguments.
 * @param argv Program name, "run", "stop" or "hold", and the files.
 * @return 0, FAILED or CANNOT_TRACE.
 */
int main(int argc, char **argv) {
    enum mode mode;
    if (argc < 2)
        return FAILED;
    if (!strcmp(argv[1], "run"))
        mode = RUN;
    else if (!strcmp(argv[1], "stop"))
        mode = STOP;
    else if (!strcmp(argv[1], "hold"))
        mode = HOLD;
    else
        return FAILED;
    if (mode == HOLD) {
        /* Both are inherited. The place of the mmap area depends on the limit. */
        struct rlimit stack;
        if (getrlimit(RLIMIT_STACK, &stack) != 0)
            return FAILED;
        stack.rlim_cur = 8 << 20;
        if (setrlimit(RLIMIT_STACK, &stack) != 0)
            return FAILED;
        printf("randomize=%d\n", personality(ADDR_NO_RANDOMIZE) == -1);
    }
    int null = open("/dev/null", O_RDWR | O_CLOEXEC);
    if (null < 0)
        return FAILED;
    for (int i = 2; i < argc; i++) {
        int result = run_one(argv[i], mode, null);
        if (result)
            return result;
    }
    return 0;
}
