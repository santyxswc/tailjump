/*
 * @file trace-me.c
 * @brief Asks to be traced by its parent.
 * @details It fails if a debugger already does it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <sys/ptrace.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    if (ptrace(PTRACE_TRACEME, 0, 0, 0) != 0)
        return emulated("somebody traces the program");
    // Once is enough.
    return ptrace(PTRACE_TRACEME, 0, 0, 0) == -1 ? real() : emulated("it can be traced twice");
}
