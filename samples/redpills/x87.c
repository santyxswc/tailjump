/*
 * @file x87.c
 * @brief Computes with the floating-point unit of 1980.
 * @details Every x86-64 processor has it, and emulators leave it out or are
 *          not exact.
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
    uint64_t parts[2] = {0, 0};

    __asm__ volatile("fninit\n\tfldpi\n\tfstpt %0" : "=m"(parts) : : "memory");
    // The 64 bits of the fraction of pi.
    return parts[0] == 0xc90fdaa22168c235 ? real() : emulated("pi has another value");
}
