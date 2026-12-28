/*
 * @file hypervisor.c
 * @brief Asks cpuid for a hypervisor.
 * @details It says that a virtual machine is one, which it is. In that case
 *          the answer of the real processor is "emulated" too.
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
    uint32_t answer[4];

    ask(1, answer);
    if (answer[2] >> 31)
        return emulated("the bit of the hypervisor is set");
    ask(0x40000000, answer);
    for (const char *const *name = (const char *const[]){"KVMK", "TCGT", "VMwa", "Micr", "VBox", "XenV", NULL};
         *name; name++)
        if (memcmp(&answer[1], *name, 4) == 0)
            return emulated("a hypervisor gives its name");
    return real();
}
