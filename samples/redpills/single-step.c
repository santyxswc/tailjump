/*
 * @file single-step.c
 * @brief Asks the processor to stop after one instruction.
 * @details It sets the trap flag, as a debugger does to go step by step.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <signal.h>
#include <ucontext.h>

#include "redpill.h"

/** @brief Whether the handler was called. */
static volatile sig_atomic_t handled;

/**
 * @brief Notes that it was called. The kernel clears the flag for the handler,
 *        and here it is cleared for the program.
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
    handled = 1;
    ((ucontext_t *)context)->uc_mcontext.gregs[REG_EFL] &= ~0x100;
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
    __asm__ volatile("pushfq\n\torq $0x100, (%%rsp)\n\tpopfq\n\tnop" : : : "cc", "memory");
    return handled ? real() : emulated("the trap flag does nothing");
}
