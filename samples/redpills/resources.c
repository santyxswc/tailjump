/*
 * @file resources.c
 * @brief Counts the processors and the memory.
 * @details A machine for analysis is often small. This asks for one processor
 *          and 1 GiB.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sched.h>
#include <sys/sysinfo.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct sysinfo machine;
    cpu_set_t processors;

    if (sched_getaffinity(0, sizeof(processors), &processors) != 0)
        return emulated("the processors cannot be counted");
    if (sysinfo(&machine) != 0)
        return emulated("the memory cannot be measured");
    if (machine.totalram / 1024 * machine.mem_unit < 1024 * 1024)
        return emulated("there is little memory");
    return CPU_COUNT(&processors) < 1 ? emulated("there is no processor") : real();
}
