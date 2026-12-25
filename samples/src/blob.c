/*
 * @file blob.c
 * @brief Sample that looks packed in some way and is not: it carries data that
 *        does not compress, a large zeroed array, or both.
 * @details Built with -DBLOB_SECTION="..." the data of noise.bin goes to that
 *          section, and with -DZEROED=N there is an array of N bytes in .bss.
 *          Its output is the one of hello.c.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#include <stddef.h>
#include <stdio.h>

#ifdef BLOB_SECTION
/* The assembler includes the file, so the data never passes through C. */
__asm__(".pushsection " BLOB_SECTION "\n"
        ".globl blob\n"
        ".globl blob_end\n"
        "blob: .incbin \"noise.bin\"\n"
        "blob_end:\n"
        ".popsection\n");

/** @brief First byte of the data. */
extern const volatile unsigned char blob[] __attribute__((visibility("hidden")));

/** @brief End of the data. */
extern const volatile unsigned char blob_end[] __attribute__((visibility("hidden")));
#endif

#ifdef ZEROED
/** @brief Memory without contents in the file. */
static volatile unsigned char zeroed[ZEROED];
#endif

/**
 * @brief Reads the data, writes the array and prints the message.
 *
 * @return 0 if everything is as expected, 1 otherwise.
 */
int main(void)
{
    unsigned int different = 0;

#ifdef BLOB_SECTION
    for (const volatile unsigned char *byte = blob; byte < blob_end; byte++) {
        different |= *byte ^ blob[0];
    }
#else
    different = 1;
#endif
#ifdef ZEROED
    for (size_t i = 0; i < ZEROED; i++) {
        different |= zeroed[i];
        zeroed[i] = 1;
    }
#endif
    return different == 0 || puts("hello from tailjump") == EOF;
}
