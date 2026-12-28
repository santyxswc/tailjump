/*
 * @file layout.c
 * @brief Looks at where its memory is.
 * @details The stack is at the end of the addresses, what mmap gives is below
 *          it, and the heap is after the program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/mman.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    static int data;
    uintptr_t stack = (uintptr_t)__builtin_frame_address(0);
    uintptr_t mapped = (uintptr_t)mmap(NULL, 4096, PROT_READ, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    uintptr_t heap = (uintptr_t)sbrk(0);

    if (stack >> 40 != 0x7f)
        return emulated("the stack is somewhere else");
    // Linux takes up to 2^44 bytes away from the address of the stack.
    if (mapped >> 40 < 0x60 || mapped > stack)
        return emulated("mmap gives another address");
    return heap > (uintptr_t)&data ? real() : emulated("the heap is before the program");
}
