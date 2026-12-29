; @file loader.asm
; @brief The last layer of toypack: puts the program in memory and starts it.
; @details A flat binary that runs at any address. The packer writes the block
;          of parameters at its end, and after it a record for each segment and
;          their contents. It uses two system calls, mmap and mprotect.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.6.0
; @copyright Apache-2.0

bits 64
default rel
%include "common.inc"

; @brief Leaves every register as it is after execve, zero, and jumps.
; @param r15 The stack pointer of the program. The word below it has the address.
%macro LEAVE 0
        mov     rsp, r15
        xor     eax, eax
        xor     ebx, ebx
        xor     ecx, ecx
        xor     edx, edx
        xor     esi, esi
        xor     edi, edi
        xor     ebp, ebp
        xor     r8d, r8d
        xor     r9d, r9d
        xor     r10d, r10d
        xor     r11d, r11d
        xor     r12d, r12d
        xor     r13d, r13d
        xor     r14d, r14d
        xor     r15d, r15d
        jmp     [rsp - 8]
%endmacro

; @brief Maps, copies, protects and jumps.
start:
        mov     rsp, r15                ; whatever the layer before did
        mov     rdi, [span]
        mov     rsi, [span_size]
        mov     edx, 3                  ; PROT_READ | PROT_WRITE
        mov     r10d, 0x22              ; MAP_PRIVATE | MAP_ANONYMOUS
        test    rdi, rdi
        jz      .map
        or      r10d, 0x10              ; MAP_FIXED
.map:
        mov     r8, -1
        xor     r9d, r9d
        mov     eax, 9                  ; mmap
        syscall
        cmp     rax, -4096
        ja      fail
        mov     r13, rax
        sub     r13, [span]             ; how far the program is from its addresses

        lea     rbx, [end]
        mov     ebp, [segments]
.copy:
        mov     rdi, [rbx]
        add     rdi, r13
        lea     rsi, [end]
        add     rsi, [rbx + 24]
        mov     rcx, [rbx + 8]
        rep movsb
        add     rbx, 40
        dec     ebp
        jnz     .copy

        test    dword [flags], SPLIT
        jz      .header
        lea     rsi, [template]
        lea     rdi, [generated]
        mov     ecx, template_size
        rep movsb
        lea     rbx, [end]
        mov     ebp, [segments]
.correct:
        mov     rdi, [rbx]
        add     rdi, r13
        mov     rcx, [rbx + 8]
        lea     rax, [generated]
        call    rax
        add     rbx, 40
        dec     ebp
        jnz     .correct

.header:
        test    dword [flags], WIPE_HEADER
        jz      .protect
        mov     rdi, [headers]
        add     rdi, r13
        xor     eax, eax
        mov     ecx, 64                 ; sizeof(Elf64_Ehdr)
        rep stosb

.protect:
        lea     rbx, [end]
        mov     ebp, [segments]
.segment:
        mov     rdi, [rbx]
        add     rdi, r13
        mov     rsi, rdi
        add     rsi, [rbx + 16]
        and     rdi, -4096
        sub     rsi, rdi
        mov     edx, [rbx + 32]
        mov     eax, 10                 ; mprotect
        syscall
        test    rax, rax
        jnz     fail
        add     rbx, 40
        dec     ebp
        jnz     .segment

        ; What the C library reads: where the program headers are, and how many.
        FIND_AUXV
.entry:
        mov     rax, [rdi]
        test    rax, rax
        jz      .start
        cmp     eax, 3                  ; AT_PHDR
        jne     .count
        mov     rdx, [table]
        add     rdx, r13
        mov     [rdi + 8], rdx
.count:
        cmp     eax, 5                  ; AT_PHNUM
        jne     .address
        mov     edx, [table_count]
        mov     [rdi + 8], rdx
.address:
        cmp     eax, 6                  ; AT_PAGESZ
        jne     .declared
        test    dword [flags], NO_PAGE_SIZE
        jz      .next
        lea     rdx, [page_entry]
        mov     [rdx], rdi
        test    dword [flags], FAREWELL
        jnz     .next
        mov     qword [rdi], 1          ; AT_IGNORE
        jmp     .next
.declared:
        cmp     eax, 9                  ; AT_ENTRY
        jne     .next
        lea     rdx, [entry_value]
        mov     [rdx], rdi
        add     qword [rdx], 8
        test    dword [flags], KEEP_AUXV
        jnz     .own
        mov     rdx, [entry]
        add     rdx, r13
        mov     [rdi + 8], rdx
        jmp     .next
.own:
        ; What the kernel wrote, if a layer changed it.
        mov     rdx, [own_entry]
        add     rdx, r14
        mov     [rdi + 8], rdx
.next:
        add     rdi, 16
        jmp     .entry

.start:
        mov     rax, [entry]
        add     rax, r13
        test    dword [flags], FAREWELL
        jnz     say_farewell
        test    dword [flags], MOVE_STACK
        jz      .stay
        COPY_STACK
.stay:
        mov     [r15 - 8], rax
        LEAVE

; @brief Generates the last code of the packer and jumps to it. It does nothing
;        for the program: by then all of it is in memory.
; @param rax Where the program starts.
; @param r14 The file header of the packed file.
; @param r15 The stack pointer that the kernel gave.
say_farewell:
        lea     rbx, [last]
        mov     [last_entry], rax
        mov     [last_stack], r15
        mov     rcx, [page_entry]
        mov     [last_page], rcx
        mov     rdi, [entry_value]
        mov     [last_auxv], rdi
        mov     rcx, [rdi]
        mov     [last_value], rcx
        mov     ecx, [flags]
        and     ecx, MOVE_STACK
        mov     [last_move], rcx
        test    dword [flags], LATE_CODE
        jz      .copy
        mov     word [farewell], 0xed31 ; xor ebp, ebp
.copy:
        lea     rsi, [farewell]
        mov     rdi, rbx
        mov     ecx, farewell_size
        rep movsb

        test    dword [flags], LATE_HEADER
        jz      .auxiliary
        mov     rax, rbx
        sub     rax, r14
        add     rax, [base]
        mov     [r14 + 24], rax         ; e_entry
.auxiliary:
        test    dword [flags], LATE_AUXV
        jz      .stack
        mov     rdi, [entry_value]
        mov     [rdi], rbx
.stack:
        test    dword [flags], LATE_HIDE
        jz      .jump
        push    -1
.jump:
        jmp     rbx

; @brief The last code of the packer, executed from a copy. It is long enough not
;        to be taken for a trampoline, and it undoes the lies.
farewell:
        xchg    ax, ax
        mov     ecx, 24
.wait:
        dec     ecx
        jnz     .wait
        mov     r15, [last_stack]
        mov     rsp, r15
        mov     rdi, [last_auxv]
        mov     rax, [last_value]
        mov     [rdi], rax
        mov     rdi, [last_page]
        test    rdi, rdi
        jz      .leave
        mov     qword [rdi], 1          ; AT_IGNORE
.leave:
        cmp     qword [last_move], 0
        je      .stay
        COPY_STACK
.stay:
        mov     rax, [last_entry]
        mov     [r15 - 8], rax
        LEAVE
align 8, db 0
last_entry:     dq 0
last_stack:     dq 0
last_auxv:      dq 0
last_value:     dq 0
last_page:      dq 0
last_move:      dq 0
farewell_size   equ $ - farewell

last:           times farewell_size db 0
; Where AT_PAGESZ is, if it has to be erased, and where the value of AT_ENTRY is.
page_entry:     dq 0
entry_value:    dq 0

; @brief Ends with code 127, if the kernel does not give the memory.
fail:
        mov     edi, 127
        mov     eax, 60                 ; exit
        syscall

; @brief Corrects every other block of a segment. It is executed from a copy, so
;        it is generated code that writes a part of the program again.
; @param rdi The first byte.
; @param rcx How many.
template:
        xor     eax, eax
.byte:
        cmp     rax, rcx
        jae     .done
        test    eax, BLOCK
        jz      .skip
        xor     byte [rdi + rax], SPLIT_KEY
.skip:
        inc     rax
        jmp     .byte
.done:
        ret
template_size   equ $ - template

generated:      times template_size db 0

align 8, db 0
; The parameters.
flags:          dd 0
segments:       dd 0                    ; how many records there are after this
span:           dq 0                    ; first address of the program, or 0 for any
span_size:      dq 0
entry:          dq 0                    ; e_entry of the program
own_entry:      dq 0                    ; from the file header of the packed file to its first instruction
headers:        dq 0                    ; address of the file header of the program
table:          dq 0                    ; address of its program headers
base:           dq 0                    ; address of the file header of the packed file, as it has it
table_count:    dd 0
                dd 0
end:
