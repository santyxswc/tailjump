/*
 * @file thread.c
 * @brief Does its work in another thread.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <pthread.h>

#include "redpill.h"

/**
 * @brief What the thread does.
 *
 * @param result Where it leaves a number.
 *
 * @return Nothing of interest.
 */
static void *work(void *result)
{
    *(int *)result = 42;
    return NULL;
}

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    int result = 0;
    pthread_t thread;

    if (pthread_create(&thread, NULL, work, &result) != 0)
        return emulated("there are no threads");
    pthread_join(thread, NULL);
    return result == 42 ? real() : emulated("the thread did nothing");
}
