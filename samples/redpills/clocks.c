/*
 * @file clocks.c
 * @brief Compares the clocks that a program can ask.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/time.h>
#include <time.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct timespec precise;
    struct timespec up;
    struct timeval day;
    time_t seconds = time(NULL);
    time_t after;

    clock_gettime(CLOCK_REALTIME, &precise);
    gettimeofday(&day, NULL);
    clock_gettime(CLOCK_BOOTTIME, &up);
    // The program can be stopped for any time between two of them. `time` can be
    // a little behind the others.
    after = time(NULL) + 1;
    if (precise.tv_sec < seconds || precise.tv_sec > after || day.tv_sec < seconds || day.tv_sec > after)
        return emulated("two clocks do not agree");
    // Any date before this file was written.
    if (seconds < 1766000000)
        return emulated("the date is in the past");
    return up.tv_sec < 60 ? emulated("the machine was just turned on") : real();
}
