; @file generates.asm
; @brief A program that generates code after it started, as a compiler that runs
;        with the program does.
; @details It asks for memory, copies a function there, makes it executable and
;          no longer writable, and calls it for each half of the message. That
;          is generated code executed for the first time, in a program that is
;          not packed. When it is packed, it is not where the program starts.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.6.0
; @copyright Apache-2.0

bits 64
default rel

global _start

section .text

; @brief Generates the function, calls it twice and exits with code 0, or with 1
;        if there is no memory.
_start:
        xor     ebp, ebp
        xor     edi, edi
        mov     esi, 4096
        mov     edx, 3                  ; PROT_READ | PROT_WRITE
        mov     r10d, 0x22              ; MAP_PRIVATE | MAP_ANONYMOUS
        mov     r8, -1
        xor     r9d, r9d
        mov     eax, 9                  ; mmap
        syscall
        cmp     rax, -4096
        ja      .fail
        mov     rbx, rax

        lea     rsi, [template]
        mov     rdi, rbx
        mov     ecx, template_size
        rep movsb
        mov     rdi, rbx
        mov     esi, 4096
        mov     edx, 5                  ; PROT_READ | PROT_EXEC
        mov     eax, 10                 ; mprotect
        syscall
        test    eax, eax
        jnz     .fail

        lea     rsi, [message]
        mov     edx, 6
        call    rbx
        lea     rsi, [message + 6]
        mov     edx, message_size - 6
        call    rbx
        xor     edi, edi
        jmp     .exit
.fail:
        mov     edi, 1
.exit:
        mov     eax, 60                 ; exit
        syscall

; @brief Writes to the standard output. It is executed from the copy.
; @param rsi The text.
; @param rdx Its size.
template:
        mov     eax, 1                  ; write
        mov     edi, 1
        syscall
        ret
template_size   equ $ - template

section .rodata

message:        db "hello from tailjump", 10
message_size    equ $ - message
