; @file xor.asm
; @brief Decrypts what follows it, in place, and goes there.
; @details It is a program (nasm -f elf64), or a layer of another one (nasm
;          -f bin). NEXT is the file with what follows, encrypted with KEY by
;          cipher.c. OEP_OFFSET is the distance from there to the hidden
;          program. With -DFALL there is no jump: execution continues into
;          what was decrypted.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

%ifidn __?OUTPUT_FORMAT?__, elf64
global _start
global oep
oep             equ next + OEP_OFFSET
section .text
_start:
%endif

; @brief Decrypts and jumps.
start:
        lea     rsi, [next]
        mov     ecx, next_size
.byte:
        xor     byte [rsi], KEY
        inc     rsi
        dec     ecx
        jnz     .byte
%ifndef FALL
        lea     rax, [next]
        jmp     rax
%endif

next:
                incbin NEXT
next_size       equ $ - next
