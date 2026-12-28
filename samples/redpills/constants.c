/*
 * @file constants.c
 * @brief Looks for the numbers that tailjump always gives.
 * @details Whoever has read its source knows them.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <string.h>
#include <sys/utsname.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct utsname names;

    if (getpid() == 4242 && getppid() == 4200)
        return emulated("the numbers of the processes are those of tailjump");
    if (uname(&names) != 0)
        return emulated("uname fails");
    return strcmp(names.nodename, "localhost") == 0 ? emulated("the machine has no name") : real();
}
