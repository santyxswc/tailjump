/*
 * @file undefined.c
 * @brief Looks at a result that the manuals leave undefined.
 * @details bsf of zero leaves its destination as it was in every processor.
 *          AMD documents it, and Intel only since 2023.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    uint64_t forward = 0x1234;
    uint64_t backward = 0x5678;

    __asm__ volatile("bsf %1, %0" : "+r"(forward) : "r"((uint64_t)0) : "cc");
    __asm__ volatile("bsr %1, %0" : "+r"(backward) : "r"((uint64_t)0) : "cc");
    return forward == 0x1234 && backward == 0x5678 ? real() : emulated("bsf of zero writes something");
}
