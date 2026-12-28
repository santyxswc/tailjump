/*
 * @file environment.c
 * @brief Looks at its name, its variables and its user.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @param argc How many arguments there are.
 *
 * @param argv The arguments.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(int argc, char **argv)
{
    static const char *const names[] = {"sample", "malware", "virus", "sandbox"};

    const char *name;

    if (argc < 1 || argv[0][0] == 0)
        return emulated("the program has no name");
    name = strrchr(argv[0], '/') ? strrchr(argv[0], '/') : argv[0];
    for (size_t i = 0; i < sizeof(names) / sizeof(*names); i++)
        if (strstr(name, names[i]))
            return emulated("the program has the name of a sample");
    if (getenv("PATH") == NULL || getenv("HOME") == NULL)
        return emulated("the environment is empty");
    if (getenv("LD_PRELOAD") != NULL)
        return emulated("something is loaded before");
    return getppid() == 1 && getpid() < 10 ? emulated("almost nothing runs") : real();
}
