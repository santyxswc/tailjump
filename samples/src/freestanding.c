/*
 * @file freestanding.c
 * @brief Static program without a C library, with enough code for UPX 3.96.
 * @details Its code is the one of rounds.h. Built with -nostdlib. Its output is
 *          the one of hello.c.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#include <stdint.h>

#include "rounds.h"

/**
 * @brief Makes a system call with three arguments.
 *
 * @param number Number of the call.
 *
 * @param first First argument.
 *
 * @param second Second argument.
 *
 * @param third Third argument.
 *
 * @return What the kernel returns.
 */
static long call(long number, long first, const void *second, long third)
{
    long result;

    __asm__ volatile("syscall"
                     : "=a"(result)
                     : "a"(number), "D"(first), "S"(second), "d"(third)
                     : "rcx", "r11", "memory");
    return result;
}

/** @brief Prints the message and exits with 0, or with 1 if it cannot. */
__attribute__((noreturn, used)) static void start(void)
{
    static const char message[] = "hello from tailjump\n";
    volatile uint32_t seed = 1;
    long size = sizeof(message) - 1;
    int failed;

    seed = mix(seed);
    failed = call(1, 1, message, size) != size;
    for (;;) {
        call(60, failed, 0, 0);
    }
}

/* The kernel starts the program with an aligned stack and without a return
 * address, which is not how the compiler expects a function to be called. */
__asm__(".globl _start\n"
        "_start: xor %ebp, %ebp\n"
        "call start\n");
