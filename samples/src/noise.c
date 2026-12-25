/*
 * @file noise.c
 * @brief Writes bytes that do not compress, the same ones every time.
 * @details A tool of samples/build.sh, and not a sample: blob.c embeds its
 *          output. usage: noise COUNT >FILE
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

/**
 * @brief Writes the bytes to the standard output.
 *
 * @param argc Number of arguments.
 *
 * @param argv The number of bytes.
 *
 * @return 0 if they were written, 1 otherwise.
 */
int main(int argc, char **argv)
{
    uint32_t state = 0x2545f491;

    if (argc != 2) {
        return 1;
    }
    for (long left = atol(argv[1]); left > 0; left--) {
        /* xorshift32. Its high byte has no pattern that a compressor finds. */
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        putchar((int)(state >> 24));
    }
    return fflush(stdout) != 0;
}
