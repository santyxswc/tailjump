/*
 * @file float.c
 * @brief Sample that prints a floating-point number.
 * @details The printf of musl does it with the x87 unit, which the emulator does
 *          not have. samples/run.sh checks that it says so.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

#include <stdio.h>

/**
 * @brief Prints a line and a number.
 *
 * @return 0 if both were written, 1 otherwise.
 */
int main(void)
{
    volatile double number = 0.1;

    return puts("hello from tailjump") == EOF || fflush(stdout) != 0 || printf("%.20f\n", number) < 0;
}
