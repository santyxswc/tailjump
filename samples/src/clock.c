/*
 * @file clock.c
 * @brief Sample that measures the time in every way it can, and looks for a
 *        clock that contradicts another one.
 * @details Its output is the same on any machine. In the emulator the time is
 *          virtual, and docs/running.md says how it advances.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

#define _GNU_SOURCE

#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/random.h>
#include <sys/time.h>
#include <time.h>
#include <x86intrin.h>

/** @brief Nanoseconds in a second. */
#define SECOND 1000000000

/**
 * @brief Reads a clock.
 *
 * @param clock Which one.
 *
 * @return The time in nanoseconds, or 0 if it cannot be read.
 */
static int64_t read_clock(clockid_t clock)
{
    struct timespec now;

    if (clock_gettime(clock, &now) != 0) {
        return 0;
    }
    return (int64_t)now.tv_sec * SECOND + now.tv_nsec;
}

/**
 * @brief Prints whether something is as it should.
 *
 * @param what The sentence.
 *
 * @param holds Whether it is true.
 *
 * @return 0 if it is, 1 otherwise.
 */
static int check(const char *what, int holds)
{
    printf("%s: %s\n", what, holds ? "yes" : "no");
    return !holds;
}

/**
 * @brief Compares the clocks.
 *
 * @return How many things are not as they should.
 */
int main(void)
{
    const struct timespec nap = {0, 20 * 1000 * 1000};
    const int64_t steady = read_clock(CLOCK_MONOTONIC);
    const int64_t date = read_clock(CLOCK_REALTIME);
    const uint64_t cycles = __rdtsc();
    unsigned char one[16] = {0};
    unsigned char two[16] = {0};
    struct timeval day;
    time_t seconds;
    int wrong = 0;

    wrong += check("the clocks can be read", steady > 0 && date > 0);
    wrong += check("it is later than 2020", date / SECOND > 1577836800);
    wrong += check("a nap ends", nanosleep(&nap, NULL) == 0);
    wrong += check("it took as long as it should", read_clock(CLOCK_MONOTONIC) - steady >= nap.tv_nsec);
    wrong += check("the date knows", read_clock(CLOCK_REALTIME) - date >= nap.tv_nsec);
    wrong += check("the counter of cycles too", __rdtsc() - cycles > (uint64_t)nap.tv_nsec / 10);
    seconds = time(NULL);
    gettimeofday(&day, NULL);
    wrong += check("the other two agree",
                   day.tv_sec - seconds <= 1 && seconds - date / SECOND <= 2 && seconds >= date / SECOND);
    wrong += check("there are random bytes",
                   getrandom(one, sizeof(one), 0) == 16 && getrandom(two, sizeof(two), 0) == 16);
    wrong += check("they change", memcmp(one, two, sizeof(one)) != 0);
    return wrong;
}
