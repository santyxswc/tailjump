/*
 * @file proc.c
 * @brief Opens files of /proc that every process has.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <fcntl.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    static const char *const paths[] = {"/proc/self/maps", "/proc/cpuinfo", "/proc/version"};

    for (size_t i = 0; i < sizeof(paths) / sizeof(*paths); i++) {
        int file = open(paths[i], O_RDONLY);

        if (file < 0) {
            printf("emulated: %s does not exist\n", paths[i]);
            return 1;
        }
        close(file);
    }
    return real();
}
