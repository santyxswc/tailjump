; @file original.asm
; @brief The program inside upx-shape.asm, a whole ELF file.
; @details It is linked at the address where upx-shape.asm puts it, with one
;          segment that has the headers too. Its output is the one of hello.c
;          if the number of arguments and AT_ENTRY are where a program
;          expects them.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

global _start

section .text

; @brief Looks for AT_ENTRY, checks it, writes the message and exits with code
;        0. The code is 1 if the stack is wrong.
_start:
        xor     ebp, ebp
        mov     rsi, rsp
        lodsq                           ; the number of arguments
        lea     rsi, [rsi + rax * 8 + 8]
.variable:
        lodsq
        test    rax, rax
        jnz     .variable
.entry:
        lodsq
        mov     rdx, rax
        lodsq
        test    rdx, rdx
        jz      .wrong
        cmp     rdx, 9                  ; AT_ENTRY
        jne     .entry
        lea     rcx, [_start]
        cmp     rax, rcx
        jne     .wrong
        mov     eax, 1                  ; write
        mov     edi, 1
        lea     rsi, [message]
        mov     edx, message_size
        syscall
        xor     edi, edi
        jmp     .exit
.wrong:
        mov     edi, 1
.exit:
        mov     eax, 60                 ; exit
        syscall

message:        db "hello from tailjump", 10
message_size    equ $ - message
