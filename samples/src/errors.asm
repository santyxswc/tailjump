; @file errors.asm
; @brief Static program without libc that writes to both outputs and checks the
;        errors of write.
; @details Built with nasm -f elf64 and ld. The exit code is 0, or the number of
;          the first check that fails. The standard output must not be /dev/null,
;          which does not read what it receives.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.3.0
; @copyright Apache-2.0

bits 64
default rel

global _start

section .rodata

message:        db "hello from tailjump", 10
message_size    equ $ - message
complaint:      db "this goes to the standard error", 10
complaint_size  equ $ - complaint

section .text

; @brief Calls write and fails if it does not return what is expected: the
;        number of the check, the descriptor, the address, the size and the
;        result.
%macro check_write 5
        mov     ebx, %1
        mov     eax, 1
        mov     rdi, %2
        lea     rsi, [%3]
        mov     rdx, %4
        syscall
        cmp     rax, %5
        jne     failed
%endmacro

; @brief Makes the calls and exits.
_start:
        check_write 1, 1, message, message_size, message_size
        check_write 2, 2, complaint, complaint_size, complaint_size
        check_write 3, 1, abs 8, 4, -14             ; nothing is mapped: EFAULT
        check_write 4, 99, message, message_size, -9 ; not open: EBADF
        check_write 5, 99, abs 8, 4, -9             ; the descriptor goes first
        check_write 6, 1, message, 0, 0
        check_write 7, 1, message, -1, -14          ; beyond the address space
        mov     rax, 0x100000001                    ; the descriptor has 32 bits
        check_write 8, rax, message, message_size, message_size

        mov     ebx, 9
        mov     eax, 5000                           ; no such system call
        syscall
        cmp     rax, -38                            ; ENOSYS
        jne     failed

        lea     rdx, [.next]                        ; what syscall leaves behind
        mov     ebx, 10
        mov     eax, 5000
        syscall
.next:
        cmp     rcx, rdx
        jne     failed
        xor     ebx, ebx
failed:
        mov     eax, 60                             ; exit
        mov     edi, ebx
        syscall
