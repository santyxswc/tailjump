; @file generator.asm
; @brief A program that generates code after it started.
; @details Like payload.asm, but the message is written by a function that
;          the program copies to its own memory first, and calls twice. That
;          function is generated code that is executed for the first time,
;          and it is not where the program starts.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

; @brief Copies the function, calls it for each half of the message and exits
;        with code 0.
start:
        xor     ebp, ebp
        lea     rsi, [template]
        lea     rdi, [generated]
        mov     ecx, template_size
        rep movsb
        lea     rbx, [generated]
        lea     rsi, [message]
        mov     edx, 6
        call    rbx
        lea     rsi, [message + 6]
        mov     edx, message_size - 6
        call    rbx
        mov     eax, 60                 ; exit
        xor     edi, edi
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

message:        db "hello from tailjump", 10
message_size    equ $ - message

; The section is a whole number of pages in memory, so these bytes exist.
align 16
generated:      times template_size db 0
