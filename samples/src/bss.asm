; @file bss.asm
; @brief Static program without libc whose writable segment has no contents.
; @details There is no .data, so the loadable segment of .bss has a size of zero
;          in the file, like the memory that a packer reserves. Built with
;          nasm -f elf64 and ld. Its output is the one of hello.c.
;          With -DBLOB the code also carries the data of noise.bin, so the program
;          has the structure of a packed file and is not one.
; @author Santiago Caicedo
; @date 2026-12-25
; @since 0.2.0
; @copyright Apache-2.0

bits 64
default rel

global _start

section .rodata

message:        db "hello from tailjump", 10
message_size    equ $ - message

section .bss

buffer:         resb 1 << 20

section .text

; @brief Copies the message to the buffer, writes it and exits with code 0.
_start:
        lea     rsi, [message]
        lea     rdi, [buffer]
        mov     ecx, message_size
        rep movsb
        mov     eax, 1                  ; write
        mov     edi, 1
        lea     rsi, [buffer]
        mov     edx, message_size
        syscall
        mov     eax, 60                 ; exit
        xor     edi, edi
        syscall

%ifdef BLOB
                incbin "noise.bin"
%endif
