/*
 * @file randomization.c
 * @brief Looks whether the addresses are the ones without randomization.
 * @details Debuggers switch it off, and the stack then ends at the last
 *          address.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/auxv.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    // The path of the program is the last thing in the stack.
    uintptr_t path = getauxval(AT_EXECFN);

    return path >> 12 == 0x7fffffffe ? emulated("the addresses are not random") : real();
}
