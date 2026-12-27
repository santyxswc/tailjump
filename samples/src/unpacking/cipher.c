/*
 * @file cipher.c
 * @brief Encrypts a file for the self-unpacking samples.
 * @details Reads the standard input and writes each byte, combined with the
 *          key in the argument, to the standard output. Doing it twice gives
 *          the input back.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

#include <stdio.h>
#include <stdlib.h>

/**
 * @brief Encrypts the standard input.
 *
 * @param argc Two.
 *
 * @param argv The name of the program and the key, a number.
 *
 * @return 0, or 1 if the arguments or the output are wrong.
 */
int main(int argc, char **argv)
{
    int byte;
    int key;

    if (argc != 2)
        return 1;
    key = (int)strtol(argv[1], NULL, 0) & 0xff;
    while ((byte = getchar()) != EOF)
        putchar(byte ^ key);
    return fflush(stdout) == 0 && !ferror(stdin) ? 0 : 1;
}
