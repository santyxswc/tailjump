/*
 * @file load.c
 * @brief Loads a shared library and calls its function run.
 * @details A tool of samples/build.sh, and not a sample. usage: load LIBRARY
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

#include <dlfcn.h>
#include <stdio.h>
#include <string.h>
#include <sys/resource.h>

/**
 * @brief Loads the library and calls the function.
 *
 * @param argc Number of arguments.
 *
 * @param argv The path of the library, with a slash.
 *
 * @return What the function returns, or 1 if it cannot be called.
 */
int main(int argc, char **argv)
{
    void *library = NULL;
    void *symbol = NULL;
    int (*run)(void);
    /* Some packed libraries crash, which needs no core dump. With 0 the kernel
     * still starts the program that collects them on the host, and with 1 not. */
    const struct rlimit core = {1, 1};

    setrlimit(RLIMIT_CORE, &core);
    if (argc == 2) {
        library = dlopen(argv[1], RTLD_NOW);
    }
    if (library != NULL) {
        symbol = dlsym(library, "run");
    }
    if (symbol == NULL) {
        fprintf(stderr, "load: the library cannot be used\n");
        return 1;
    }
    /* C has no conversion from an object to a function. */
    memcpy(&run, &symbol, sizeof(run));
    return run();
}
