; @file write.asm
; @brief Shellcode that writes a line and exits.
; @details It finds its text with a call, which leaves its address in the stack,
;          as code that does not know where it is does. It has no zeros before
;          the text, because a string function would stop there.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.5.0
; @copyright Apache-2.0

bits 64
default rel

; @brief Goes over the text to come back with its address.
start:
        jmp     short .text

.back:
        pop     rsi
        push    1
        pop     rax                     ; write
        mov     edi, eax
        push    message_size
        pop     rdx
        syscall
        push    60                      ; exit
        pop     rax
        xor     edi, edi
        syscall

.text:
        call    .back
message:        db "hello from tailjump", 10
message_size    equ $ - message
