/*
 * @file features.c
 * @brief Compares what the kernel and the processor say.
 * @details AT_HWCAP is EDX of leaf 1.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/auxv.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    // Those that a program uses: fpu, tsc, cx8, cmov, clflush, mmx, fxsr, sse and
    // sse2. The kernel can hide the others, and does in some virtual machines.
    const uint32_t used = 1 | 1 << 4 | 1 << 8 | 1 << 15 | 1 << 19 | 7 << 23 | 1 << 26;
    uint32_t answer[4];

    ask(1, answer);
    return (getauxval(AT_HWCAP) & used) == (answer[3] & used) ? real() : emulated("AT_HWCAP is not what cpuid says");
}
