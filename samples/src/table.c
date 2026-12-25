/*
 * @file table.c
 * @brief Sample with a large constant table, which every UPX release packs.
 * @details UPX 3.96 refuses the other samples because they are too small.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

#include <stddef.h>
#include <stdio.h>

/** @brief Size of the table in bytes. */
#define TABLE_SIZE 400000

/**
 * @brief The table. Its first and last bytes are set, and the rest are zero.
 *
 * It is volatile so that the compiler has to keep it and read all of it.
 */
static const volatile unsigned char table[TABLE_SIZE] = {
    1, 2, 3, [TABLE_SIZE - 1] = 4
};

/**
 * @brief Adds up the table and prints the result.
 *
 * @return 0 if it was written, 1 otherwise.
 */
int main(void)
{
    unsigned int sum = 0;

    for (size_t i = 0; i < TABLE_SIZE; i++) {
        sum += table[i];
    }
    return printf("the table adds up to %u\n", sum) < 0;
}
