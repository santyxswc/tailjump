/*
 * @file loopback.c
 * @brief Connects to a port of its own machine where nobody listens.
 * @details The kernel refuses it at once, with a network or without one.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

#include <arpa/inet.h>
#include <errno.h>
#include <netinet/in.h>
#include <sys/socket.h>

#include "redpill.h"

/**
 * @brief Tests and answers.
 *
 * @return 0 if the machine seems real, 1 if not.
 */
int main(void)
{
    struct sockaddr_in address = {.sin_family = AF_INET, .sin_port = htons(1)};
    int file = socket(AF_INET, SOCK_STREAM, 0);

    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (file < 0)
        return emulated("there are no sockets");
    if (connect(file, (struct sockaddr *)&address, sizeof(address)) == 0)
        return emulated("somebody listens at port 1");
    return errno == ECONNREFUSED ? real() : emulated("the machine cannot reach itself");
}
