; @file program.asm
; @brief Makes a program of a flat binary.
; @details CODE is the file. It is the way to run shellcode on this machine, to
;          see that it does what its source says.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.5.0
; @copyright Apache-2.0

bits 64
default rel

global _start
section .text
_start:
                incbin CODE
