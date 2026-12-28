/*
 * @file hello.go
 * @brief Prints a line. Its runtime starts threads and collects garbage, so it
 *        asks the kernel for much more than a C program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

// Package main is the smallest program with the runtime of Go.
package main

import "os"

// @brief Prints the line of the samples.
func main() {
	os.Stdout.WriteString("hello from tailjump\n")
}
