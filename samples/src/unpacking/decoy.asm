; @file decoy.asm
; @brief Executes a generated function that is not the program.
; @details The first layer decrypts a function, calls it and uses what it
;          returns as the key for the program in NEXT. The function is the
;          first code that is written and then executed, and its end is not
;          the end of the packer.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

global _start
global oep
oep             equ next

section .text

; @brief Decrypts the function, calls it, decrypts the program and jumps to it.
_start:
        lea     rsi, [function]
        mov     ecx, function_size
        mov     al, 0x5a
        call    decrypt
        lea     rbx, [function]
        call    rbx
        lea     rsi, [next]
        mov     ecx, next_size
        call    decrypt
        lea     rbx, [next]
        jmp     rbx

; @brief Decrypts bytes in place.
; @param rsi The first byte.
; @param ecx How many.
; @param al The key.
decrypt:
        xor     byte [rsi], al
        inc     rsi
        dec     ecx
        jnz     decrypt
        ret

; mov eax, KEY and ret, encrypted with 0x5a.
function:       db 0xb8 ^ 0x5a, KEY ^ 0x5a, 0x5a, 0x5a, 0x5a, 0xc3 ^ 0x5a
function_size   equ $ - function

next:
                incbin NEXT
next_size       equ $ - next
