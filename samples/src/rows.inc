; @file rows.inc
; @brief The part that the tables of system calls have in common: the form of a
;        row, and the code that makes each call and prints what it returns.
; @details The program that includes it has a table, from the label table to the
;          label table_end. It ends with exit code 0.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.5.0
; @copyright Apache-2.0

bits 64
default rel

global _start

; What is printed: the value, only that it is not an error, or the eight bytes at
; an address, without making any call.
VALUE           equ 0
SUCCESS         equ 1
PEEK            equ 2

; @brief A row of the table: what to print, the number and the arguments.
%macro row 2-8 0, 0, 0, 0, 0, 0
        dq      %1, %2, %3, %4, %5, %6, %7, %8
%endmacro

section .data

line:           db "000 "
digits:         db "0000000000000000", 10
line_size       equ $ - line
known:          db "    is an address", 10
known_size      equ $ - known

section .text

; @brief Makes the calls of the table and exits.
_start:
        lea     rbx, [table]
        xor     ebp, ebp
.next:
        cmp     qword [rbx], PEEK
        jne     .call
        mov     rax, [rbx + 8]
        mov     r12, [rax]
        jmp     .result
.call:
        mov     rax, [rbx + 8]
        mov     rdi, [rbx + 16]
        mov     rsi, [rbx + 24]
        mov     rdx, [rbx + 32]
        mov     r10, [rbx + 40]
        mov     r8, [rbx + 48]
        mov     r9, [rbx + 56]
        syscall
        mov     r12, rax
.result:

        ; The position, with three digits.
        mov     eax, ebp
        mov     ecx, 10
        lea     rsi, [line + 2]
        mov     r13d, 3
.position:
        xor     edx, edx
        div     ecx
        add     dl, '0'
        mov     [rsi], dl
        dec     rsi
        dec     r13d
        jnz     .position

        ; The value, with sixteen.
        lea     rsi, [digits]
        mov     rax, r12
        mov     ecx, 16
        lea     r14, [hexadecimal]
.digit:
        mov     r13, rax
        shr     r13, 60
        mov     dl, [r14 + r13]
        mov     [rsi], dl
        inc     rsi
        shl     rax, 4
        dec     ecx
        jnz     .digit

        lea     rsi, [line]
        cmp     qword [rbx], SUCCESS
        jne     .print
        cmp     r12, -4096
        ja      .print
        mov     eax, [line]
        lea     rsi, [known]
        mov     [rsi], eax
        mov     byte [rsi + 3], ' '
        mov     edx, known_size
        jmp     .write
.print:
        mov     edx, line_size
.write:
        mov     eax, WRITE
        mov     edi, 1
        syscall
        add     rbx, 64
        inc     ebp
        lea     rax, [table_end]
        cmp     rbx, rax
        jb      .next

        mov     eax, 60                             ; exit
        xor     edi, edi
        syscall

section .rodata

hexadecimal:    db "0123456789abcdef"
