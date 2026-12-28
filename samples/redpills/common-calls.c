/*
 * @file common-calls.c
 * @brief Makes system calls that nobody leaves out.
 * @details None of them needs anything from the machine.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <errno.h>
#include <signal.h>
#include <sys/syscall.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    static const long calls[] = {SYS_sched_yield, SYS_getpgid, SYS_umask, SYS_times};

    if (sigaltstack(NULL, &(stack_t){0}) != 0)
        return emulated("sigaltstack is missing");
    for (size_t i = 0; i < sizeof(calls) / sizeof(*calls); i++)
        if (syscall(calls[i], 0) == -1 && errno == ENOSYS)
            return emulated("a common system call is missing");
    return real();
}
