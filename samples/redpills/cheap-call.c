/*
 * @file cheap-call.c
 * @brief Compares the cost of a system call with that of an addition.
 * @details Entering the kernel takes tens of cycles in any processor.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/syscall.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    uint64_t best = UINT64_MAX;

    for (int i = 0; i < 1000; i++) {
        uint64_t start = ticks();
        uint64_t took;
        long result;

        __asm__ volatile("syscall"
                         : "=a"(result)
                         : "a"(SYS_getppid)
                         : "rcx", "r11", "memory");
        took = ticks() - start;
        if (took < best)
            best = took;
    }
    return best < 30 ? emulated("a system call costs nothing") : real();
}
