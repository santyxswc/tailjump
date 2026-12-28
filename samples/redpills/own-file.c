/*
 * @file own-file.c
 * @brief Reads its own file and compares it with its memory.
 * @details A program that was unpacked, patched or renamed is found.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <fcntl.h>
#include <string.h>
#include <sys/auxv.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    unsigned char file[64];
    // The program headers are after the file header.
    const unsigned char *memory = (const unsigned char *)getauxval(AT_PHDR) - sizeof(file);
    int descriptor = open("/proc/self/exe", O_RDONLY);

    if (descriptor < 0)
        return emulated("the program cannot open itself");
    if (read(descriptor, file, sizeof(file)) != sizeof(file))
        return emulated("the program cannot read itself");
    return memcmp(file, memory, sizeof(file)) == 0 ? real() : emulated("the file is another one");
}
