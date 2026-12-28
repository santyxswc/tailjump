/*
 * @file frequency.c
 * @brief Measures the frequency of the time-stamp counter.
 * @details No processor that announces what this one does runs at exactly 1
 *          GHz.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <time.h>

#include "redpill.h"

/**
 * @brief Reads the clock of the kernel.
 *
 * @return Nanoseconds.
 */
static int64_t now(void)
{
    struct timespec time;

    clock_gettime(CLOCK_MONOTONIC, &time);
    return time.tv_sec * 1000000000 + time.tv_nsec;
}

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    // The counter is read outside of the clock on both sides, so a pause in the
    // middle can only make it look faster, and no processor is as slow as 1 GHz.
    uint64_t counter = ticks();
    int64_t start = now();
    int64_t passed;

    do
        passed = now() - start;
    while (passed < 20000000);
    counter = ticks() - counter;
    // In thousandths of a cycle for each nanosecond.
    counter = counter * 1000 / (uint64_t)passed;
    return counter >= 999 && counter <= 1001 ? emulated("the counter runs at exactly 1 GHz") : real();
}
