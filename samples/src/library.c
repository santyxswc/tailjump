/*
 * @file library.c
 * @brief Shared library with enough code for every UPX release.
 * @details The code is the one of rounds.h. samples/build.sh loads it with
 *          load.c, which calls run. Its output is the one of hello.c.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#include <stdint.h>
#include <stdio.h>

#include "rounds.h"

/**
 * @brief Runs the code and prints the message.
 *
 * @return 0 if it was written, 1 otherwise.
 */
int run(void)
{
    volatile uint32_t seed = 1;

    seed = mix(seed);
    return puts("hello from tailjump") == EOF;
}
