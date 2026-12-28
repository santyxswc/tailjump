/*
 * @file redpill.h
 * @brief What every program here answers.
 * @details Each program of this directory uses one technique with which
 *          hostile programs find out that they are analysed. It prints "real"
 *          and ends with 0, or "emulated" with the reason and ends with 1. If
 *          it could not test anything it ends with 2. docs/anti-emulation.md
 *          has the results.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#ifndef REDPILL_H
#define REDPILL_H

#include <stdint.h>
#include <stdio.h>

/**
 * @brief Answers that the machine seems real.
 *
 * @return The code to end with.
 */
static inline int real(void)
{
    puts("real");
    return 0;
}

/**
 * @brief Answers that the machine is emulated.
 *
 * @param why What gave it away.
 *
 * @return The code to end with.
 */
static inline int emulated(const char *why)
{
    printf("emulated: %s\n", why);
    return 1;
}

/**
 * @brief Says that the test was not possible.
 *
 * @param why What failed.
 *
 * @return The code to end with.
 */
static inline int unknown(const char *why)
{
    printf("unknown: %s\n", why);
    return 2;
}

/**
 * @brief Reads the time-stamp counter, after everything before it is done.
 *
 * @return Its value.
 */
static inline uint64_t ticks(void)
{
    uint32_t low;
    uint32_t high;

    __asm__ volatile("lfence\n\trdtsc" : "=a"(low), "=d"(high));
    return (uint64_t)high << 32 | low;
}

/**
 * @brief Asks the processor what it is.
 *
 * @param leaf The question.
 *
 * @param[out] answer EAX, EBX, ECX and EDX.
 */
static inline void ask(uint32_t leaf, uint32_t answer[4])
{
    __asm__ volatile("cpuid"
                     : "=a"(answer[0]), "=b"(answer[1]), "=c"(answer[2]), "=d"(answer[3])
                     : "a"(leaf), "c"(0));
}

#endif
