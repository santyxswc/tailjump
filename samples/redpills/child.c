/*
 * @file child.c
 * @brief Does its work in another process.
 * @details An analysis that follows only the first one sees nothing.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/wait.h>
#include <unistd.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    int status;
    pid_t child = fork();

    if (child < 0)
        return emulated("there are no other processes");
    if (child == 0)
        _exit(42);
    if (waitpid(child, &status, 0) != child)
        return emulated("the other process is lost");
    return WIFEXITED(status) && WEXITSTATUS(status) == 42 ? real() : emulated("it did something else");
}
