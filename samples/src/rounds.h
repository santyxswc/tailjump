/*
 * @file rounds.h
 * @brief A long chain of rounds, each with its own constants, to have code.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#ifndef ROUNDS_H
#define ROUNDS_H

#include <stdint.h>

/** @brief One round. It depends on the previous ones, so none can be removed. */
#define ROUND(n)                                     \
    a = (a ^ (b >> ((n) % 23 + 5))) * (2 * (n) + 3); \
    b += (a << ((n) % 19 + 7)) ^ ((n) * 0x9e3779b9u);

/** @brief Four rounds. */
#define ROUNDS4(n) ROUND(n) ROUND((n) + 1) ROUND((n) + 2) ROUND((n) + 3)

/** @brief Sixteen rounds. */
#define ROUNDS16(n) ROUNDS4(n) ROUNDS4((n) + 4) ROUNDS4((n) + 8) ROUNDS4((n) + 12)

/** @brief Sixty-four rounds. */
#define ROUNDS64(n) ROUNDS16(n) ROUNDS16((n) + 16) ROUNDS16((n) + 32) ROUNDS16((n) + 48)

/**
 * @brief Mixes a number through all the rounds.
 *
 * @param seed The number.
 *
 * @return The result, which is never used as anything but a number.
 */
static uint32_t mix(uint32_t seed)
{
    uint32_t a = seed;
    uint32_t b = ~seed;

    ROUNDS64(0u) ROUNDS64(64u) ROUNDS64(128u) ROUNDS64(192u)
    ROUNDS64(256u) ROUNDS64(320u) ROUNDS64(384u) ROUNDS64(448u)
    return a ^ b;
}

#endif
