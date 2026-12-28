/*
 * @file breakpoints.c
 * @brief Looks for int3 in its own code, and for changes in it.
 * @details A debugger writes that instruction where it has to stop. The code
 *          is also added up twice, before and after it is executed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include "redpill.h"

/** @brief End of the code, from the linker. */
extern const unsigned char etext[];

/**
 * @brief Adds up the code from this function on.
 *
 * @return The sum.
 */
__attribute__((noinline)) static uint32_t sum(void)
{
    uint32_t total = 0;

    for (const unsigned char *byte = (const unsigned char *)&sum; byte < etext; byte++)
        total = total * 31 + *byte;
    return total;
}

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    uint32_t before = sum();

    if (*(const volatile unsigned char *)&sum == 0xcc || *(const volatile unsigned char *)&main == 0xcc)
        return emulated("there is a breakpoint");
    return sum() == before ? real() : emulated("the code changed");
}
