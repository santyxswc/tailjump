/*
 * @file modified.c
 * @brief Changes the instruction that is executed next.
 * @details A processor sees the change at once. An emulator that keeps what it
 *          decoded executes the old one. It does it in one page, and with an
 *          instruction that is in two.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <string.h>
#include <sys/mman.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    // mov byte [rip + 1], 7; mov eax, 1; ret. The first one writes the 1.
    static const uint8_t code[] = {0xc6, 0x05, 1, 0, 0, 0, 7, 0xb8, 1, 0, 0, 0, 0xc3};
    static const size_t places[] = {0, 4096 - 9, 4096 - 8, 4096 - 3};
    uint8_t *memory = mmap(NULL, 8192, PROT_READ | PROT_WRITE | PROT_EXEC,
                           MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);

    if (memory == MAP_FAILED)
        return unknown("there is no memory");
    for (size_t i = 0; i < sizeof(places) / sizeof(*places); i++) {
        int (*function)(void);

        memcpy(memory + places[i], code, sizeof(code));
        function = (int (*)(void))(memory + places[i]);
        if (function() != 7)
            return emulated("it executed the old instruction");
        // Now it is decoded, and changes again.
        memory[places[i] + 6] = 9;
        if (function() != 9)
            return emulated("it executed the instruction of the last time");
    }
    return real();
}
