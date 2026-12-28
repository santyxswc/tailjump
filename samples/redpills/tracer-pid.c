/*
 * @file tracer-pid.c
 * @brief Reads who traces it in /proc/self/status.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <stdlib.h>
#include <string.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    char line[256];
    FILE *status = fopen("/proc/self/status", "r");

    if (status == NULL)
        return emulated("/proc/self/status does not exist");
    while (fgets(line, sizeof(line), status))
        if (strncmp(line, "TracerPid:", 10) == 0)
            return atoi(line + 10) == 0 ? real() : emulated("somebody traces the program");
    return emulated("/proc/self/status says nothing of a tracer");
}
