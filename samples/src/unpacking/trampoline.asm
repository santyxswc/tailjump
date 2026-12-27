; @file trampoline.asm
; @brief Reaches the program through a trampoline in the same page.
; @details The first layer copies the program in NEXT, encrypted with KEY, to
;          memory that was zero, and writes a trampoline right after it. The
;          trampoline is the first generated code that is executed. It is in
;          the page of the program, and in the same layer.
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

; @brief Copies and decrypts the program, writes the trampoline and jumps to it.
_start:
        lea     rsi, [next]
        lea     rdi, [target]
        mov     rbx, rdi
        mov     ecx, next_size
.byte:
        lodsb
        xor     al, KEY
        stosb
        dec     ecx
        jnz     .byte
        mov     rax, rdi
        mov     dword [rdi], 0xe3ff9090 ; nop, nop, jmp rbx
        jmp     rax

next:
                incbin NEXT
next_size       equ $ - next

; Executable, and without contents in the file.
section .target nobits alloc exec write align=4096

target:         resb 4096
