/*
 * @file random.c
 * @brief Asks for random bytes twice.
 * @details The first 16 are those of the auxiliary vector. The ones here are
 *          what tailjump gives with its usual seed.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <string.h>
#include <sys/auxv.h>
#include <sys/random.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    static const unsigned char usual[16] = {
        0xaf, 0xcd, 0x1d, 0x7b, 0x39, 0xa8, 0x20, 0xe2,
        0xf4, 0x65, 0xb9, 0xa1, 0x6a, 0x9e, 0x78, 0x6e,
    };
    const void *given = (const void *)getauxval(AT_RANDOM);
    unsigned char bytes[2][16];

    if (getrandom(bytes, sizeof(bytes), 0) != sizeof(bytes))
        return emulated("there are no random bytes");
    if (memcmp(bytes[0], bytes[1], 16) == 0)
        return emulated("random bytes repeat");
    return memcmp(given, usual, 16) == 0 ? emulated("AT_RANDOM is that of tailjump") : real();
}
