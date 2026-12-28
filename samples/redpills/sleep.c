/*
 * @file sleep.c
 * @brief Sleeps, and looks whether the time passed.
 * @details A sandbox that skips the sleep and forgets the clock is found.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <time.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct timespec wait = {0, 200000000};
    struct timespec before;
    struct timespec after;
    uint64_t start = ticks();
    int64_t passed;

    clock_gettime(CLOCK_MONOTONIC, &before);
    if (nanosleep(&wait, NULL) != 0)
        return emulated("nanosleep fails");
    clock_gettime(CLOCK_MONOTONIC, &after);
    passed = (after.tv_sec - before.tv_sec) * 1000000000 + after.tv_nsec - before.tv_nsec;
    if (passed < wait.tv_nsec)
        return emulated("the clock did not advance while it slept");
    if (ticks() - start < 100000000)
        return emulated("the time-stamp counter did not advance while it slept");
    return real();
}
