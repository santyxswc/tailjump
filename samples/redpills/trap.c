/*
 * @file trap.c
 * @brief Executes int3 with a handler for it.
 * @details A debugger keeps the signal. The program goes on only if it
 *          arrives.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <signal.h>

#include "redpill.h"

/** @brief Whether the handler was called. */
static volatile sig_atomic_t handled;

/**
 * @brief Notes that it was called. The program goes on after int3.
 *
 * @param number The signal.
 *
 * @param information What happened.
 *
 * @param context The registers.
 */
static void handle(int number, siginfo_t *information, void *context)
{
    (void)number;
    (void)information;
    (void)context;
    handled = 1;
}

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct sigaction action = {.sa_sigaction = handle, .sa_flags = SA_SIGINFO};

    if (sigaction(SIGTRAP, &action, NULL) != 0)
        return emulated("a handler cannot be installed");
    __asm__ volatile("int3");
    return handled ? real() : emulated("nobody called the handler");
}
