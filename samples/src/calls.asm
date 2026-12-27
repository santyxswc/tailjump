; @file calls.asm
; @brief Static program without libc that makes system calls about memory and
;        files, most of them wrong, and prints what each one returns.
; @details Built with nasm -f elf64 and ld. The output is a line for each call:
;          its position and the value of RAX in hexadecimal, or a word if the
;          value depends on the machine. samples/run.sh compares the output on
;          this machine with that of the emulator.
;
;          The answers cannot depend on the machine, so this is left out, and
;          the tests of tailjump-linux have it:
;          - The end of the address space of 47 bits. With five-level page
;            tables the kernel lets a program map memory above it, and munmap
;            up to there removes everything. BEYOND is too much for both.
;          - Address 0 with MAP_FIXED: vm.mmap_min_addr decides it.
;          - Large mappings that can be written, even with MAP_NORESERVE:
;            vm.overcommit_memory decides them.
;          - Opening the program to write to it, or to truncate it: some
;            kernels (from 6.11 on, until it was reverted) allow it while it
;            runs.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.4.0
; @copyright Apache-2.0

bits 64
default rel

global _start

; Numbers of the system calls.
READ            equ 0
WRITE           equ 1
OPEN            equ 2
CLOSE           equ 3
LSEEK           equ 8
MMAP            equ 9
MPROTECT        equ 10
MUNMAP          equ 11
BRK             equ 12
PREAD           equ 17
MSYNC           equ 26
FTRUNCATE       equ 77
READLINK        equ 89
OPENAT          equ 257
MEMFD           equ 319

; Protections and flags of mmap.
NONE            equ 0
R               equ 1
RW              equ 3
RX              equ 5
SHARED          equ 1
PRIVATE         equ 2
VALIDATE        equ 3
FIXED           equ 0x10
ANON            equ 0x20
LOW             equ 0x40
GROWSDOWN       equ 0x100
NORESERVE       equ 0x4000
NOREPLACE       equ 0x100000

; Addresses where nothing is mapped at the start.
A               equ 0x10000000
B               equ 0x20000000
C               equ 0x30000000
D               equ 0x38000000
PAGE            equ 0x1000
BEYOND          equ 1 << 56
TERABYTE        equ 1 << 40

; What is printed: the value, or only that it is not an error.
VALUE           equ 0
SUCCESS         equ 1

; @brief A row of the table: what to print, the number and the arguments.
%macro row 2-8 0, 0, 0, 0, 0, 0
        dq      %1, %2, %3, %4, %5, %6, %7, %8
%endmacro

section .data

table:
        ; mmap, in the order of its checks
        row VALUE, MMAP, A, PAGE, RW, PRIVATE | ANON, -1, 1
        row VALUE, MMAP, 0, 0, RW, PRIVATE, 99, 0
        row VALUE, MMAP, 0, 0, RW, PRIVATE | ANON, -1, 0
        row VALUE, MMAP, 0, -1, RW, PRIVATE | ANON, -1, 0
        row VALUE, MMAP, 0, BEYOND, RW, PRIVATE | ANON, -1, 0
        row VALUE, MMAP, A + 1, PAGE, RW, PRIVATE | ANON | FIXED, -1, 0
        row VALUE, MMAP, BEYOND, PAGE, RW, PRIVATE | ANON | FIXED, -1, 0
        row VALUE, MMAP, 0, PAGE, RW, ANON, -1, 0
        row VALUE, MMAP, 0, PAGE, RW, VALIDATE | ANON, -1, 0
        row VALUE, MMAP, A, 3 * PAGE, RW, PRIVATE | ANON | FIXED, -1, 0
        row VALUE, MMAP, A + PAGE, PAGE, R, PRIVATE | ANON | NOREPLACE, -1, 0
        row VALUE, MMAP, A + 3 * PAGE, 1, R, PRIVATE | ANON | NOREPLACE, -1, 0
        row VALUE, MMAP, B, PAGE, RW, PRIVATE | ANON, -1, 0
        row VALUE, MMAP, B + 0x3123, PAGE, RW, PRIVATE | ANON, -1, 0
        row SUCCESS, MMAP, B, PAGE, RW, PRIVATE | ANON, -1, 0
        row SUCCESS, MMAP, 1, PAGE, RW, PRIVATE | ANON, -1, 0
        row SUCCESS, MMAP, 0, PAGE, RW, PRIVATE | ANON | LOW, -1, 0
        row SUCCESS, MMAP, 0, PAGE, RW, SHARED | ANON, -1, 0
        row SUCCESS, MMAP, 0, PAGE, RW, PRIVATE | ANON | NORESERVE, -1, 0
        ; a terabyte that cannot be written, which no setting counts
        row SUCCESS, MMAP, 0, TERABYTE, NONE, PRIVATE | ANON, -1, 0
        ; open, whose first descriptor is 3
        row VALUE, OPEN, 8, 0
        row VALUE, OPEN, empty, 0
        row VALUE, OPEN, long_path, 0
        row VALUE, OPEN, long_name, 0
        row VALUE, OPEN, nowhere, 0
        row VALUE, OPEN, own_slash, 0
        row VALUE, OPEN, own_child, 0
        row VALUE, OPEN, own, 0q300
        row VALUE, OPEN, own, 0q200000
        row VALUE, OPEN, own, 0q400000
        row VALUE, OPEN, own, 0
        row VALUE, OPENAT, -100, own_dots, 0q2000000
        row VALUE, OPENAT, 3, name, 0
        row VALUE, OPENAT, 99, name, 0
        row VALUE, OPENAT, 99, own, 0q10000000
        row VALUE, READ, 5, buffer, 4
        row VALUE, MMAP, 0, PAGE, R, PRIVATE, 5, 0
        row VALUE, CLOSE, 5
        row VALUE, CLOSE, 5
        row VALUE, CLOSE, 4
        ; the program as a file
        row VALUE, READ, 3, buffer, 4
        row VALUE, WRITE, 1, buffer + 1, 3
        row VALUE, WRITE, 3, buffer, 4
        row VALUE, FTRUNCATE, 3, 0
        row VALUE, LSEEK, 3, 0, 1
        row VALUE, LSEEK, 3, -5, 1
        row VALUE, LSEEK, 3, 0, 9
        row VALUE, LSEEK, 3, -4, 2
        row VALUE, READ, 3, buffer, 16
        row VALUE, READ, 3, buffer, 16
        row VALUE, PREAD, 3, buffer, 4, 1
        row VALUE, PREAD, 3, buffer, 4, -1
        row VALUE, PREAD, 3, 8, 4, 0
        row VALUE, PREAD, 3, B + PAGE - 10, 20, 0
        row VALUE, PREAD, 3, B, -1, 0
        row SUCCESS, MMAP, 0, PAGE, RW, PRIVATE, 3, 0
        row VALUE, MMAP, C, PAGE, RW, SHARED, 3, 0
        row VALUE, MMAP, C, PAGE, R, SHARED | FIXED, 3, 0
        row VALUE, WRITE, 1, C + 1, 3
        row VALUE, MPROTECT, C, PAGE, RW
        row VALUE, MPROTECT, C, PAGE, RX
        row VALUE, MMAP, C, PAGE, R, VALIDATE | NOREPLACE, 3, 0
        row VALUE, MMAP, C, PAGE, R, VALIDATE | NOREPLACE | FIXED, 3, 0
        row VALUE, MMAP, C + PAGE, PAGE, R, VALIDATE | NOREPLACE, 3, 0
        row VALUE, MMAP, 0, PAGE, R, PRIVATE | GROWSDOWN, 3, 0
        row VALUE, MMAP, 0, PAGE, R, PRIVATE, 3, 0x7ffffffffffff000
        row VALUE, MMAP, 0, PAGE, R, 0, 3, 0
        ; readlink
        row VALUE, READLINK, own, buffer, 0
        row VALUE, READLINK, own, buffer, -1
        row VALUE, READLINK, own, buffer, 1
        row VALUE, WRITE, 1, buffer, 1
        row VALUE, READLINK, own, 8, 1
        row VALUE, READLINK, nowhere, buffer, 1
        row VALUE, READLINK, 8, buffer, 1
        row VALUE, READLINK, empty, buffer, 1
        ; munmap and mprotect: a hole in the middle of A
        row VALUE, MUNMAP, A + 1, PAGE
        row VALUE, MUNMAP, A, 0
        row VALUE, MUNMAP, A, BEYOND
        row VALUE, MUNMAP, -PAGE, PAGE
        row VALUE, MUNMAP, D, PAGE
        row VALUE, MUNMAP, A + PAGE, 1
        row VALUE, MPROTECT, A + 1, PAGE, R
        row VALUE, MPROTECT, A + 1, 0, R
        row VALUE, MPROTECT, D, 0, 0x100
        row VALUE, MPROTECT, A, PAGE, 0x100
        row VALUE, MPROTECT, A, -1, R
        row VALUE, MPROTECT, D, PAGE, R
        row VALUE, MPROTECT, A, 3 * PAGE, R
        row VALUE, PREAD, 3, A, 1, 0
        row VALUE, PREAD, 3, A + 2 * PAGE, 1, 0
        row VALUE, MPROTECT, A + 2 * PAGE, 1, NONE
        row VALUE, WRITE, 1, A + 2 * PAGE, 1
        ; msync
        row VALUE, MSYNC, A, PAGE, 8
        row VALUE, MSYNC, A, PAGE, 5
        row VALUE, MSYNC, A + 1, PAGE, 4
        row VALUE, MSYNC, A, PAGE, 4
        row VALUE, MSYNC, D, 0, 4
        row VALUE, MSYNC, D, PAGE, 1
        row VALUE, MSYNC, A, 3 * PAGE, 4
        row VALUE, MSYNC, D, -1, 4
        ; brk returns the break in every case
        row SUCCESS, BRK, 0
        row SUCCESS, BRK, 1
        row SUCCESS, BRK, -1
        ; memfd_create, whose descriptor is 4
        row VALUE, MEMFD, 8, 0
        row VALUE, MEMFD, name, 0x20
        row VALUE, MEMFD, name, 0x18
        row VALUE, MEMFD, long_name + 6, 0
        row VALUE, MEMFD, long_name + 7, 0
        row VALUE, READ, 4, 8, 4
        row VALUE, WRITE, 4, own, 14
        row VALUE, LSEEK, 4, 6, 0
        row VALUE, READ, 4, buffer, 100
        row VALUE, WRITE, 1, buffer, 8
        row VALUE, FTRUNCATE, 4, -1
        row VALUE, FTRUNCATE, 99, 0
        row VALUE, FTRUNCATE, 4, 2 * PAGE + 1
        row VALUE, MMAP, D, 4 * PAGE, RW, SHARED | FIXED, 4, 0
        row VALUE, PREAD, 3, D + 1, 3, 1
        row VALUE, PREAD, 4, buffer, 6, 0
        row VALUE, WRITE, 1, buffer, 6
        row VALUE, WRITE, 4, D + 3 * PAGE, 1
        row VALUE, WRITE, 4, D + 2 * PAGE, 2 * PAGE
        row VALUE, LSEEK, 4, 0, 2
        row VALUE, FTRUNCATE, 4, PAGE
        row VALUE, WRITE, 1, D + PAGE, 1
        row VALUE, CLOSE, 4
        row VALUE, WRITE, 1, D, 6
        row VALUE, LSEEK, 4, 0, 0
        row VALUE, MMAP, D, PAGE, RW, SHARED, 4, 0
        row VALUE, CLOSE, 3
        row VALUE, CLOSE, -1
table_end:

own:            db "/proc/self/exe", 0
own_slash:      db "/proc/self/exe/", 0
own_child:      db "/proc/self/exe/child", 0
own_dots:       db "//proc/./self/../self/exe", 0
nowhere:        db "/nowhere/../nowhere/file", 0
name:           db "name"
empty:          db 0
long_name:      times 256 db "n"
                db 0
long_path:      times 2048 db "./"
                db 0

line:           db "000 "
digits:         db "0000000000000000", 10
line_size       equ $ - line
known:          db "    is an address", 10
known_size      equ $ - known

section .bss

buffer:         resb 4096

section .text

; @brief Makes the calls of the table and exits.
_start:
        lea     rbx, [table]
        xor     ebp, ebp
.next:
        mov     rax, [rbx + 8]
        mov     rdi, [rbx + 16]
        mov     rsi, [rbx + 24]
        mov     rdx, [rbx + 32]
        mov     r10, [rbx + 40]
        mov     r8, [rbx + 48]
        mov     r9, [rbx + 56]
        syscall
        mov     r12, rax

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
