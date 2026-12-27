; @file payload.asm
; @brief The program that the self-unpacking samples hide.
; @details A flat binary that runs at any address, without libc. Its output
;          is the one of hello.c. It starts at its first byte, so that byte
;          is the original entry point.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

; @brief Writes the message and exits with code 0.
start:
        xor     ebp, ebp
        mov     eax, 1                  ; write
        mov     edi, 1
        lea     rsi, [message]
        mov     edx, message_size
        syscall
        mov     eax, 60                 ; exit
        xor     edi, edi
        syscall

message:        db "hello from tailjump", 10
message_size    equ $ - message
