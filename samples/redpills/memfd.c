/*
 * @file memfd.c
 * @brief Puts code in memory without writing to memory.
 * @details The code goes to a file in memory, and is mapped to be executed.
 *          Whoever only follows the writes of the processor does not see where
 *          it came from.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/mman.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    // mov eax, 42; ret
    static const unsigned char code[] = {0xb8, 42, 0, 0, 0, 0xc3};
    int file = memfd_create("code", 0);
    int (*function)(void);

    if (file < 0 || write(file, code, sizeof(code)) != sizeof(code))
        return emulated("there are no files in memory");
    function = (int (*)(void))mmap(NULL, 4096, PROT_READ | PROT_EXEC, MAP_PRIVATE, file, 0);
    if ((void *)function == MAP_FAILED)
        return emulated("the file cannot be mapped");
    return function() == 42 ? real() : emulated("the code does something else");
}
