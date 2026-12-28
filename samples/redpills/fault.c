/*
 * @file fault.c
 * @brief Continues in the handler of a fault.
 * @details Some packers decrypt each page when it is touched for the first
 *          time.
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
 * @brief Goes on after the instruction, which has two bytes.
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
    ((ucontext_t *)context)->uc_mcontext.gregs[REG_RIP] += 2;
}

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct sigaction action = {.sa_sigaction = handle, .sa_flags = SA_SIGINFO};

    if (sigaction(SIGSEGV, &action, NULL) != 0)
        return emulated("a handler cannot be installed");
    // mov eax, [rax], with an address where there is nothing.
    __asm__ volatile(".byte 0x8b, 0x00" : : "a"(8) : "memory");
    return handled ? real() : emulated("nobody called the handler");
}
