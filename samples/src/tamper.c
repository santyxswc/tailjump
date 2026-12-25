/*
 * @file tamper.c
 * @brief Edits a packed file the way somebody who hides the packer would.
 * @details A tool of samples/build.sh, and not a sample. Every edit leaves the
 *          program working, which the script checks by running the result.
 *          usage: tamper FILE EDIT...
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#include <elf.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/** @brief Largest file that is accepted. */
#define MAX_SIZE (16u << 20)

/** @brief Bytes that the edit "append" adds. */
#define APPENDED 8192u

/** @brief Bytes that the edit "dilute" adds to the segment of the code. */
#define DILUTED 65536u

/** @brief Size of a page, for the kernel and for the segments of UPX. */
#define PAGE 4096u

/** @brief Size of the trailer that UPX leaves at the end: a header and an offset. */
#define TRAILER 36u

/** @brief The file, with room for what is appended. */
static unsigned char file[MAX_SIZE + APPENDED + DILUTED + 2 * PAGE];

/** @brief Number of bytes of the file. */
static size_t size;

/**
 * @brief Prints an error and stops.
 *
 * @param message What happened.
 */
static _Noreturn void die(const char *message)
{
    fprintf(stderr, "tamper: %s\n", message);
    exit(1);
}

/**
 * @brief Finds some bytes in the file.
 *
 * @param bytes What to look for.
 *
 * @param length Number of bytes.
 *
 * @param from Offset where the search starts.
 *
 * @return Offset of the first match, or the size of the file.
 */
static size_t find(const char *bytes, size_t length, size_t from)
{
    for (size_t at = from; at + length <= size; at++) {
        if (memcmp(file + at, bytes, length) == 0) {
            return at;
        }
    }
    return size;
}

/**
 * @brief Finds the first "UPX!", which is in the loader header (l_info).
 *
 * @return Its offset. The fields of p_info start 8 bytes later.
 */
static size_t loader_mark(void)
{
    size_t at = find("UPX!", 4, 0);

    if (at + 20 > size) {
        die("there is no loader header");
    }
    return at;
}

/**
 * @brief Fills bytes with the output of a generator that never changes.
 *
 * @param at Offset of the first byte.
 *
 * @param count Number of bytes.
 */
static void randomise(size_t at, size_t count)
{
    static uint32_t state = 0x9e3779b9;

    for (size_t i = 0; i < count; i++) {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        file[at + i] = (unsigned char)(state >> 24);
    }
}

/** @brief Erases every "UPX!" from an offset on. @param from The offset. */
static void erase_marks(size_t from)
{
    for (size_t at = find("UPX!", 4, from); at < size; at = find("UPX!", 4, at)) {
        memset(file + at, 0, 4);
    }
}

/** @brief Erases the last "UPX!". */
static void erase_last_mark(void)
{
    size_t last = size;

    for (size_t at = find("UPX!", 4, 0); at < size; at = find("UPX!", 4, at + 1)) {
        last = at;
    }
    if (last == size) {
        die("there is no mark");
    }
    memset(file + last, 0, 4);
}

/** @brief Blanks the "$Info: ... $" and "$Id: ... $" strings of the stub. */
static void erase_strings(void)
{
    static const char *const starts[] = {"$Info: ", "$Id: "};

    for (size_t i = 0; i < 2; i++) {
        size_t at = find(starts[i], strlen(starts[i]), 0);

        while (at < size) {
            do {
                file[at++] = ' ';
            } while (at < size && file[at] != '$' && file[at] >= ' ');
            if (at < size && file[at] == '$') {
                file[at] = ' ';
            }
            at = find(starts[i], strlen(starts[i]), at);
        }
    }
}

/**
 * @brief Finds the loadable segment that a packer reserves, or the other one.
 *
 * @param reserved 1 for the segment with more memory than contents, 0 for the
 * one that holds the packed program.
 *
 * @return Its program header, inside the file.
 */
static Elf64_Phdr *segment(int reserved)
{
    const Elf64_Ehdr *header = (const Elf64_Ehdr *)file;
    Elf64_Phdr *entries = (Elf64_Phdr *)(file + header->e_phoff);

    for (int i = 0; i < header->e_phnum; i++) {
        if (entries[i].p_type == PT_LOAD
            && (entries[i].p_memsz > entries[i].p_filesz) == reserved) {
            return &entries[i];
        }
    }
    die("there is no such segment");
}

/** @brief Declares a section table, which the kernel does not read. */
static void fake_sections(void)
{
    Elf64_Ehdr *header = (Elf64_Ehdr *)file;

    header->e_shoff = sizeof(Elf64_Ehdr);
    header->e_shentsize = sizeof(Elf64_Shdr);
    header->e_shnum = 1;
    header->e_shstrndx = 0;
}

/**
 * @brief Gives the reserved segment contents that no other segment loads: a copy
 * of the first page, appended to the file.
 */
static void own_contents(void)
{
    Elf64_Phdr *reserved = segment(1);
    size_t at = (size + PAGE - 1) / PAGE * PAGE;

    memcpy(file + at, file, PAGE);
    size = at + PAGE;
    reserved->p_offset = at;
    reserved->p_filesz = PAGE;
}

/** @brief Appends zeros and makes them part of the segment of the code. */
static void dilute(void)
{
    Elf64_Phdr *code = segment(0);

    memset(file + size, 0, DILUTED);
    size += DILUTED;
    code->p_filesz = size - code->p_offset;
    code->p_memsz = code->p_filesz;
}

/**
 * @brief Applies one edit.
 *
 * @param edit Its name.
 */
static void apply(const char *edit)
{
    if (strcmp(edit, "mark-first") == 0) {
        memset(file + loader_mark(), 0, 4);
    } else if (strcmp(edit, "mark-last") == 0) {
        erase_last_mark();
    } else if (strcmp(edit, "mark-all") == 0) {
        erase_marks(0);
    } else if (strcmp(edit, "sizes-zero") == 0) {
        memset(file + loader_mark() + 12, 0, 8);
    } else if (strcmp(edit, "sizes-random") == 0) {
        randomise(loader_mark() + 12, 8);
    } else if (strcmp(edit, "tail-zero") == 0) {
        memset(file + size - TRAILER, 0, TRAILER);
    } else if (strcmp(edit, "append") == 0) {
        memset(file + size, 0, APPENDED);
        size += APPENDED;
    } else if (strcmp(edit, "strings") == 0) {
        erase_strings();
    } else if (strcmp(edit, "sections") == 0) {
        fake_sections();
    } else if (strcmp(edit, "contents") == 0) {
        own_contents();
    } else if (strcmp(edit, "dilute") == 0) {
        dilute();
    } else {
        die("unknown edit");
    }
}

/**
 * @brief Reads the file, applies the edits in order and writes it back.
 *
 * @param argc Number of arguments.
 *
 * @param argv The file and the edits.
 *
 * @return 0. Every failure ends the program with 1.
 */
int main(int argc, char **argv)
{
    if (argc < 3) {
        die("usage: tamper FILE EDIT...");
    }
    FILE *stream = fopen(argv[1], "r+b");
    if (stream == NULL) {
        die("cannot open the file");
    }
    size = fread(file, 1, MAX_SIZE, stream);
    if (size < sizeof(Elf64_Ehdr) + TRAILER || !feof(stream)) {
        die("the file is too short or too large");
    }
    for (int i = 2; i < argc; i++) {
        apply(argv[i]);
    }
    rewind(stream);
    if (fwrite(file, 1, size, stream) != size || fclose(stream) != 0) {
        die("cannot write the file");
    }
    return 0;
}
