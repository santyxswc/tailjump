/*
 * @file vdso.c
 * @brief Looks for the code that the kernel puts in every process.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/auxv.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    const unsigned char *image = (const unsigned char *)getauxval(AT_SYSINFO_EHDR);

    if (image == NULL)
        return emulated("there is no vDSO");
    return image[1] == 'E' ? real() : emulated("the vDSO is not an ELF file");
}
