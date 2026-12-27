; @file stack.asm
; @brief Static program without libc that reads its initial stack.
; @details Built with nasm -f elf64 and ld. It writes a greeting and each of its
;          arguments in a line, then checks the auxiliary vector. The exit code
;          is 0, or the number of the first check that fails.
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
line_break:     db 10

section .text

; @brief Writes RDX bytes from RSI to the standard output.
write:
        mov     eax, 1
        mov     edi, 1
        syscall
        ret

; @brief Walks the stack and exits.
_start:
        mov     r12, rsp
        mov     ebx, 1
        test    r12, 15                 ; the ABI aligns it to 16 bytes
        jnz     .exit
        lea     rsi, [message]
        mov     edx, message_size
        call    write

        mov     r13, [r12]              ; argc
        lea     r14, [r12 + 8]          ; argv
.argument:
        mov     rdi, [r14]
        add     r14, 8
        test    rdi, rdi
        jz      .environment
        mov     rsi, rdi
        xor     eax, eax
        mov     rcx, -1
        repne scasb
        not     rcx
        lea     rdx, [rcx - 1]
        call    write
        lea     rsi, [line_break]
        mov     edx, 1
        call    write
        dec     r13
        jmp     .argument

.environment:
        mov     ebx, 2
        test    r13, r13                ; argc said how many there were
        jnz     .exit
.variable:
        mov     rax, [r14]
        add     r14, 8
        test    rax, rax
        jnz     .variable

        xor     r8d, r8d                ; the entries that were right
.entry:
        mov     rax, [r14]
        mov     rdx, [r14 + 8]
        add     r14, 16
        test    rax, rax                ; AT_NULL
        jz      .done
        cmp     rax, 3
        je      .headers
        cmp     rax, 4
        je      .entry_size
        cmp     rax, 6
        je      .page_size
        cmp     rax, 9
        je      .entry_point
        cmp     rax, 25
        je      .random
        jmp     .entry
.headers:                               ; AT_PHDR: 64 bytes after the magic
        cmp     dword [rdx - 64], 0x464c457f
        jne     .entry
        or      r8d, 1
        jmp     .entry
.entry_size:                            ; AT_PHENT
        cmp     rdx, 56
        jne     .entry
        or      r8d, 2
        jmp     .entry
.page_size:                             ; AT_PAGESZ
        cmp     rdx, 4096
        jne     .entry
        or      r8d, 4
        jmp     .entry
.entry_point:                           ; AT_ENTRY
        lea     rcx, [_start]
        cmp     rdx, rcx
        jne     .entry
        or      r8d, 8
        jmp     .entry
.random:                                ; AT_RANDOM: 16 bytes that can be read
        mov     rcx, [rdx]
        mov     rcx, [rdx + 8]
        or      r8d, 16
        jmp     .entry
.done:
        mov     ebx, 3
        cmp     r8d, 31
        jne     .exit
        xor     ebx, ebx
.exit:
        mov     eax, 60                 ; exit
        mov     edi, ebx
        syscall
