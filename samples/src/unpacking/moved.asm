; @file moved.asm
; @brief Moves the program after decrypting it, and erases the first copy.
; @details The first layer decrypts NEXT in place with KEY, copies it
;          somewhere else, writes zeros over the first copy and jumps to the
;          second one.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

global _start
global oep
oep             equ target

section .text

; @brief Decrypts, copies, erases and jumps.
_start:
        lea     rsi, [next]
        mov     ecx, next_size
.byte:
        xor     byte [rsi], KEY
        inc     rsi
        dec     ecx
        jnz     .byte
        lea     rsi, [next]
        lea     rdi, [target]
        mov     ecx, next_size
        rep movsb
        lea     rdi, [next]
        mov     ecx, next_size
        xor     eax, eax
        rep stosb
        lea     rax, [target]
        jmp     rax

next:
                incbin NEXT
next_size       equ $ - next

; Executable, and without contents in the file.
section .target nobits alloc exec write align=4096

target:         resb 4096
