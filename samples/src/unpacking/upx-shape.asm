; @file upx-shape.asm
; @brief Reaches the program in the steps in which the stub of UPX does.
; @details The first layer decrypts a second stage and jumps to it. The
;          second stage calls the first one back to decrypt NEXT, an ELF file
;          of one segment, moves the stack down, writes the entry point in
;          AT_ENTRY, writes a trampoline after the program and jumps to it.
;          The trampoline erases the second stage, where UPX unmaps it, and
;          jumps to the program. So the program and the second stage are in
;          one layer, and the trampoline in a deeper one. OEP is the entry
;          point and KEY the key of NEXT.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

global _start
global oep
oep             equ OEP

; How far the stack is moved.
MOVED           equ 48

section .text

; @brief Decrypts the second stage and jumps to it.
_start:
        lea     rsi, [stage]
        lea     rdi, [second]
        mov     ecx, stage_size
        mov     dl, 0
        call    decrypt
        lea     r12, [decrypt]
        lea     r13, [next]
        lea     rbx, [second]
        jmp     rbx

; @brief Copies bytes and decrypts them.
; @param rsi The first byte.
; @param rdi Where they go.
; @param ecx How many.
; @param dl The key.
decrypt:
        lodsb
        xor     al, dl
        stosb
        dec     ecx
        jnz     decrypt
        ret

; @brief The second stage. It is executed from a copy, so what it uses of the
;        first one is in registers: R12 has decrypt and R13 has next.
stage:
        mov     rsi, r13
        mov     edi, target
        mov     ecx, next_size
        mov     dl, KEY
        call    r12
        mov     r14, rdi                ; the end of the program

        ; The words from the number of arguments to AT_NULL, and AT_ENTRY.
        mov     rsi, rsp
        lea     rdi, [rsp - MOVED]
        mov     rsp, rdi
        lodsq
        stosq
.argument:
        lodsq
        stosq
        test    rax, rax
        jnz     .argument
.variable:
        lodsq
        stosq
        test    rax, rax
        jnz     .variable
.entry:
        lodsq
        stosq
        mov     rdx, rax
        lodsq
        cmp     rdx, 9                  ; AT_ENTRY
        jne     .keep
        mov     eax, OEP
.keep:
        stosq
        test    rdx, rdx
        jnz     .entry

        mov     dword [r14], 0xe2ffaaf3 ; rep stosb, jmp rdx
        mov     rdi, rbx
        mov     ecx, stage_size
        xor     eax, eax
        mov     edx, OEP
        jmp     r14
stage_size      equ $ - stage

next:
                incbin NEXT
next_size       equ $ - next

; Executable, and without contents in the file.
section .target nobits alloc exec write align=4096

target:         resb 4096
second:         resb 4096
