/*
 * @file brand.c
 * @brief Reads the vendor and the name of the processor.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <string.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    uint32_t vendor[4];
    uint32_t brand[13] = {0};
    const char *name = (const char *)brand;

    ask(0, vendor);
    if (memcmp(&vendor[1], "Genu", 4) != 0 && memcmp(&vendor[1], "Auth", 4) != 0)
        return emulated("nobody makes that processor");
    ask(0x80000000, vendor);
    if (vendor[0] < 0x80000004)
        return emulated("the processor has no name");
    for (uint32_t i = 0; i < 3; i++)
        ask(0x80000002 + i, brand + (size_t)i * 4);
    if (strstr(name, "QEMU") || strstr(name, "Virtual") || strstr(name, "KVM"))
        return emulated("the name is that of an emulator");
    return real();
}
