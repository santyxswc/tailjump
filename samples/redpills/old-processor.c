/*
 * @file old-processor.c
 * @brief Looks for what every processor of the last ten years has.
 * @details It asks for AVX, and does not execute it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    uint32_t answer[4];

    ask(1, answer);
    return answer[2] >> 28 & 1 ? real() : emulated("the processor does not have AVX");
}
