; @file hello.asm
; @brief Smallest sample: a static program without libc that prints one line.
; @details Built with nasm -f elf64 and ld. Its output is the one of hello.c.
; @author Santiago Caicedo
; @date 2026-12-24
; @since 0.1.0
; @copyright Apache-2.0

bits 64
default rel

global _start

section .rodata

message:        db "hello from tailjump", 10
message_size    equ $ - message

section .text

; @brief Writes the message to the standard output and exits with code 0.
_start:
        mov     eax, 1                  ; write
        mov     edi, 1
        lea     rsi, [message]
        mov     edx, message_size
        syscall
        mov     eax, 60                 ; exit
        xor     edi, edi
        syscall
