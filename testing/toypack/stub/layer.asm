; @file layer.asm
; @brief A layer of toypack: decrypts the next one, in place, and jumps to it.
; @details A flat binary that runs at any address. The packer writes the block
;          of parameters at its end and puts the encrypted layer after it. With
;          the flags of common.inc it says things about the next layer that are
;          not true. None of them changes what the packed program does: the
;          loader puts everything right.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.6.0
; @copyright Apache-2.0

bits 64
default rel
%include "common.inc"

; @brief Decrypts and jumps. The packer can write xor ebp, ebp over the first
;        instruction, which is how a program with a C library starts.
start:
        xchg    ax, ax
        test    r15, r15
        jnz     .started
        mov     r15, rsp
        lea     r14, [start]
        mov     eax, [header]
        sub     r14, rax
.started:
        mov     rsp, r15
        mov     r12d, [flags]

        test    r12d, CALL_DECOY
        jz      .decrypt
        lea     rsi, [template]
        lea     rdi, [generated]
        mov     ecx, template_size
        rep movsb
        lea     rbx, [generated]
        call    rbx                     ; the first generated code that is executed
        mov     rsp, r15

.decrypt:
        lea     r13, [end]
        mov     eax, [skip]
        add     r13, rax
        mov     rsi, r13
        mov     rcx, [size]
        mov     rax, [key]
        CIPHER

        test    r12d, CLAIM_HEADER
        jz      .auxiliary
        mov     rax, r13
        sub     rax, r14
        add     rax, [base]             ; what the file header would have
        mov     [r14 + 24], rax         ; e_entry
.auxiliary:
        test    r12d, CLAIM_AUXV
        jz      .stack
        FIND_AUXV
.entry:
        cmp     qword [rdi], 9          ; AT_ENTRY
        lea     rdi, [rdi + 16]
        jne     .entry
        mov     [rdi - 8], r13
.stack:
        test    r12d, HIDE_STACK
        jz      .jump
        push    -1                      ; no program has that many arguments
.jump:
        jmp     r13

; @brief A function that does nothing for the program. It is copied before it is
;        called.
template:
        mov     ecx, 64
.again:
        dec     ecx
        jnz     .again
        ret
template_size   equ $ - template

generated:      times template_size db 0

align 8, db 0
; The parameters. The packer finds them by their size, at the end.
flags:          dd 0                    ; what is done before the jump
header:         dd 0                    ; from the file header to this layer, in the first one
key:            dq 0                    ; of the next layer
size:           dq 0                    ; of the next layer
base:           dq 0                    ; address of the file header, as the packed file has it
skip:           dd 0                    ; from the end of this layer to the next one
                dd 0
end:
