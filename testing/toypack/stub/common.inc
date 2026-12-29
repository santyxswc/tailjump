; @file common.inc
; @brief The numbers that the stubs of toypack and the packer agree on.
; @details The packer has the same ones in testing/toypack/src/format.rs, and a
;          test there reads this file to compare them. docs/toypack.md has the
;          format.
;
;          Two registers have a meaning from the first stub to the program:
;          R15 has the stack pointer that the kernel gave, and R14 the address
;          of the file header of the packed program in memory. Linux starts a
;          program with zero in both.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.6.0
; @copyright Apache-2.0

; What a layer does before it jumps to the next one.
CLAIM_HEADER    equ 1                   ; the header in memory says that the next one is the program
CLAIM_AUXV      equ 2                   ; AT_ENTRY says so
HIDE_STACK      equ 4                   ; the stack is not that of a program that starts
CALL_DECOY      equ 8                   ; call a function that is generated first

; What the loader does.
KEEP_AUXV       equ 1                   ; AT_ENTRY is not corrected
WIPE_HEADER     equ 2                   ; the file header of the program is erased
SPLIT           equ 4                   ; other generated code corrects half of the program
NO_PAGE_SIZE    equ 8                   ; AT_PAGESZ is erased
FAREWELL        equ 16                  ; generated code runs between the loader and the program
; What the loader does before that code. They are the same lies as above.
LATE_HEADER     equ 32
LATE_AUXV       equ 64
LATE_HIDE       equ 128
LATE_CODE       equ 256                 ; it starts with xor ebp, ebp
MOVE_STACK      equ 512                 ; the program gets a copy of its stack, at a lower address

; The cipher: a generator of 64 bits whose highest byte is combined with each
; byte of the text.
MULTIPLIER      equ 6364136223846793005
INCREMENT       equ 1442695040888963407

; The blocks of a program that is split, and the byte that every other one of
; them is combined with.
BLOCK           equ 256
SPLIT_KEY       equ 0x5c

; @brief Decrypts bytes in place. It is the same operation as encrypting.
; @param rsi The first byte. It ends after the last one.
; @param rcx How many. It cannot be zero.
; @param rax The key.
%macro CIPHER 0
        mov     r8, MULTIPLIER
        mov     r9, INCREMENT
%%byte:
        imul    rax, r8
        add     rax, r9
        mov     rdx, rax
        shr     rdx, 56
        xor     byte [rsi], dl
        inc     rsi
        dec     rcx
        jnz     %%byte
%endmacro

; @brief Finds the auxiliary vector.
; @param r15 The stack pointer that the kernel gave.
; @return rdi The first entry.
%macro FIND_AUXV 0
        mov     rdi, [r15]
        lea     rdi, [r15 + rdi*8 + 16]
%%variable:
        add     rdi, 8
        cmp     qword [rdi - 8], 0
        jne     %%variable
%endmacro

; @brief Copies the arguments, the environment and the auxiliary vector a page
;        below. The program finds everything that it needs, and its stack pointer
;        is not the one of the packer.
; @param r15 The stack pointer that the kernel gave. It ends with that of the
;        copy.
%macro COPY_STACK 0
        FIND_AUXV
%%entry:
        cmp     qword [rdi], 0          ; AT_NULL
        lea     rdi, [rdi + 16]
        jne     %%entry
        mov     rcx, rdi
        sub     rcx, r15
        shr     ecx, 3
        mov     rsi, r15
        sub     r15, 4096
        mov     rdi, r15
        rep movsq
%endmacro
