/*
 * @file libc.c
 * @brief Sample that uses what an ordinary C program uses of its library.
 * @details samples/run.sh compares its output and its exit code with those of
 *          the emulator. It prints nothing that depends on the machine, on the
 *          time or on where the memory is. Floating-point numbers are in
 *          float.c, and the clock in clock.c.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

#define _GNU_SOURCE

#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <limits.h>
#include <locale.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/utsname.h>
#include <unistd.h>

/** @brief How many numbers are sorted. */
#define NUMBERS 1000

/** @brief How many blocks are reserved at once. */
#define BLOCKS 64

/** @brief The next number of a generator that never changes. */
static uint32_t state = 0x2545f491;

/**
 * @brief Gives a number of a fixed sequence.
 *
 * @return The number.
 */
static uint32_t next(void)
{
    state ^= state << 13;
    state ^= state >> 17;
    state ^= state << 5;
    return state;
}

/**
 * @brief Compares two numbers for qsort.
 *
 * @param left The first one.
 *
 * @param right The second one.
 *
 * @return The order of both.
 */
static int compare(const void *left, const void *right)
{
    const int32_t a = *(const int32_t *)left;
    const int32_t b = *(const int32_t *)right;

    return (a > b) - (a < b);
}

/** @brief Sorts numbers and looks for one. */
static void sort(void)
{
    static int32_t numbers[NUMBERS];
    int32_t key;
    const int32_t *found;
    int64_t sum = 0;

    for (size_t i = 0; i < NUMBERS; i++) {
        numbers[i] = (int32_t)next();
        sum += numbers[i];
    }
    key = numbers[NUMBERS / 2];
    qsort(numbers, NUMBERS, sizeof(numbers[0]), compare);
    for (size_t i = 1; i < NUMBERS; i++) {
        if (numbers[i - 1] > numbers[i]) {
            puts("not sorted");
        }
    }
    found = bsearch(&key, numbers, NUMBERS, sizeof(key), compare);
    printf("sorted: %" PRId32 " to %" PRId32 ", sum %" PRId64 ", mean %" PRId64 ", found %td\n",
           numbers[0], numbers[NUMBERS - 1], sum, sum / NUMBERS, found - numbers);
}

/** @brief Reserves, grows and frees memory of many sizes, some with mmap. */
static void allocate(void)
{
    unsigned char *blocks[BLOCKS];
    size_t sizes[BLOCKS];
    unsigned int wrong = 0;

    for (size_t i = 0; i < BLOCKS; i++) {
        sizes[i] = i % 16 == 15 ? 300000 + i : 1 + next() % 5000;
        blocks[i] = malloc(sizes[i]);
        if (blocks[i] == NULL) {
            puts("no memory");
            exit(1);
        }
        memset(blocks[i], (int)i, sizes[i]);
    }
    for (size_t i = 0; i < BLOCKS; i += 2) {
        free(blocks[i]);
        sizes[i] = 1 + next() % 9000;
        blocks[i] = calloc(1, sizes[i]);
        for (size_t at = 0; blocks[i] != NULL && at < sizes[i]; at++) {
            wrong += blocks[i][at];
        }
    }
    for (size_t i = 1; i < BLOCKS; i += 2) {
        blocks[i] = realloc(blocks[i], 2 * sizes[i]);
        for (size_t at = 0; blocks[i] != NULL && at < sizes[i]; at++) {
            wrong += blocks[i][at] != i;
        }
    }
    for (size_t i = 0; i < BLOCKS; i++) {
        free(blocks[i]);
    }
    printf("allocated: %u wrong bytes\n", wrong);
}

/** @brief Uses the functions about strings and memory. */
static void text(void)
{
    char buffer[200];
    char copy[200];
    char *rest;
    uint32_t hash = 5381;

    snprintf(buffer, sizeof(buffer), "%s|%-8s|%8s|%.3s|%c", "one", "two", "three", "fourth", '5');
    puts(buffer);
    strcpy(copy, buffer);
    memmove(copy + 3, copy, 40);
    copy[60] = '\0';
    printf("%s %zu\n", copy, strlen(copy));
    printf("%d %d %d\n", strcmp("abc", "abd") < 0, memcmp(buffer, buffer, 30), strncmp("ab", "ac", 1));
    printf("%s %s %s\n", strchr(buffer, '|'), strrchr(buffer, '|'), strstr(buffer, "thr"));
    for (rest = strtok(buffer, "| "); rest != NULL; rest = strtok(NULL, "| ")) {
        for (const char *at = rest; *at != '\0'; at++) {
            hash = hash * 33 + (unsigned char)*at;
        }
        printf("%s ", rest);
    }
    printf("%08" PRIx32 "\n", hash);
}

/** @brief Converts and divides numbers. */
static void numbers(void)
{
    static const char *const inputs[] = {"42", "-17", "0x7fff", "077", "99999999999999999999", "z"};
    volatile int64_t a = INT64_MIN + 1;
    volatile int32_t b = -7;
    volatile uint64_t c = UINT64_MAX;

    for (size_t i = 0; i < sizeof(inputs) / sizeof(inputs[0]); i++) {
        char *end;
        long value;

        errno = 0;
        value = strtol(inputs[i], &end, 0);
        printf("%ld %s '%s'\n", value, errno == 0 ? "good" : strerror(errno), end);
    }
    printf("%" PRId64 " %" PRId64 " %" PRIu64 " %" PRIu64 "\n", a / b, a % b, c / 10, c % 1000003);
    printf("%d %u %x %o %#x %+d %05d %-5d| %5.3d %hhd %lld\n", INT_MIN, UINT_MAX, 0xbeef, 8, 255, 5,
           -42, 7, 9, 300, LLONG_MIN);
}

/** @brief Asks the system for things that do not depend on the machine. */
static void ask(void)
{
    struct utsname names;
    struct stat status;
    struct sigaction action = {0};
    struct sigaction before;
    sigset_t set;
    char line[32];

    printf("%s\n", uname(&names) == 0 ? names.sysname : "no name");
    printf("%s %s\n", getenv("TAILJUMP_SAMPLE") == NULL ? "unset" : "set", setlocale(LC_ALL, ""));
    printf("%d", open("/does/not/exist", O_RDONLY));
    printf(" %s\n", strerror(errno));
    printf("%d %d\n", getpid() > 0, getuid() == geteuid());
    action.sa_handler = SIG_IGN;
    sigemptyset(&set);
    sigaddset(&set, SIGUSR1);
    printf("%d %d", sigaction(SIGUSR1, &action, NULL), sigaction(SIGUSR1, NULL, &before));
    printf(" %d", before.sa_handler == SIG_IGN);
    printf(" %d %d\n", sigprocmask(SIG_BLOCK, &set, NULL), sigismember(&set, SIGUSR1));
    printf("%d", fstat(-1, &status));
    printf(" %s\n", strerror(errno));
    printf("%d %d\n", fstat(STDOUT_FILENO, &status), status.st_size == 0);
    printf("%s\n", fgets(line, sizeof(line), stdin) == NULL ? "end of the input" : "a line");
}

/** @brief Prints the last line. */
static void last(void)
{
    puts("goodbye");
}

/**
 * @brief Does all of it.
 *
 * @param argc Number of arguments.
 *
 * @param argv The arguments.
 *
 * @return Always 7, so that it is not mistaken for a success.
 */
int main(int argc, char **argv)
{
    atexit(last);
    puts("hello from tailjump");
    for (int i = 1; i < argc; i++) {
        printf("argument %d: %s\n", i, argv[i]);
    }
    sort();
    allocate();
    text();
    numbers();
    ask();
    fprintf(stderr, "%s: %d\n", "written to the other stream", argc);
    return 7;
}
