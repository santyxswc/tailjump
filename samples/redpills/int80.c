/*
 * @file int80.c
 * @brief Makes a system call as 32-bit programs do.
 * @details The kernel accepts it from a 64-bit program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    int result;

    // getpid has the number 20 there.
    __asm__ volatile("int $0x80" : "=a"(result) : "a"(20) : "r8", "r9", "r10", "r11", "memory");
    return result == getpid() ? real() : emulated("int 0x80 gives something else");
}
