; @file strings.asm
; @brief Static program without libc that works with string instructions and
;        ends with a code other than 0.
; @details Built with nasm -f elf64 and ld. It decodes its message with a loop of
;          lodsb and stosb, copies it backwards, compares the two copies and
;          measures them. The exit code is 42 if everything agrees.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.3.0
; @copyright Apache-2.0

bits 64
default rel

global _start

key             equ 0x5a

section .rodata

; "hello from tailjump", 10, 0, each byte combined with the key.
encoded:
%assign position 0
%define text "hello from tailjump"
%strlen length text
%rep length
%assign position position + 1
%substr letter text position
                db letter ^ key
%endrep
                db 10 ^ key, 0 ^ key
encoded_size    equ $ - encoded

section .bss

decoded:        resb 64
copied:         resb 64

section .text

; @brief Decodes, copies, compares, writes, and exits with code 42 or 1.
_start:
        cld
        lea     rsi, [encoded]
        lea     rdi, [decoded]
        mov     ecx, encoded_size
.decode:
        lodsb
        xor     al, key
        stosb
        dec     ecx
        jnz     .decode

        std                             ; from the last byte to the first
        lea     rsi, [decoded + encoded_size - 1]
        lea     rdi, [copied + encoded_size - 1]
        mov     ecx, encoded_size
        rep movsb
        cld

        lea     rsi, [decoded]
        lea     rdi, [copied]
        mov     ecx, encoded_size
.compare:
        lodsb
        scasb
        jne     .failed
        dec     ecx
        jnz     .compare

        lea     rdi, [copied]           ; the length, without the final zero
        xor     eax, eax
        mov     rcx, -1
        repne scasb
        not     rcx
        dec     rcx
        cmp     rcx, encoded_size - 1
        jne     .failed

        mov     rdx, rcx
        mov     eax, 1                  ; write
        mov     edi, 1
        lea     rsi, [copied]
        syscall
        mov     edi, 42
        jmp     .exit
.failed:
        mov     edi, 1
.exit:
        mov     eax, 231                ; exit_group
        syscall
