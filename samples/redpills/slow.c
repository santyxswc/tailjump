/*
 * @file slow.c
 * @brief Measures how long a loop takes with rdtsc.
 * @details An emulator that shows the time of the host needs hundreds of
 *          cycles for each instruction. The best of several measures counts,
 *          so that a busy machine is not taken for one.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    uint64_t best = UINT64_MAX;

    for (int round = 0; round < 100; round++) {
        uint64_t start = ticks();
        uint64_t took;

        for (int i = 0; i < 1000; i++)
            __asm__ volatile("");
        took = ticks() - start;
        if (took < best)
            best = took;
    }
    // Two or three instructions in each of the 1000 rounds.
    return best > 50000 ? emulated("a loop is too slow") : real();
}
