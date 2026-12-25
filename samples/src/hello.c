/*
 * @file hello.c
 * @brief Sample that prints one line through the C library.
 * @details It is linked in several ways, and its output is the one of hello.asm.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

#include <stdio.h>

/**
 * @brief Prints the message.
 *
 * @return 0 if it was written, 1 otherwise.
 */
int main(void)
{
    return puts("hello from tailjump") == EOF;
}
