/*
 * @file steady.c
 * @brief Measures the same thing many times with rdtsc.
 * @details In a real processor the measures are never all equal.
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
    uint64_t first = 0;
    int different = 0;

    // Long enough for the timer of the kernel to interrupt it.
    for (int i = 0; i < 1000000 && different == 0; i++) {
        uint64_t start = ticks();
        uint64_t took = ticks() - start;

        if (i == 0)
            first = took;
        different += took != first;
    }
    return different == 0 ? emulated("rdtsc always takes the same") : real();
}
