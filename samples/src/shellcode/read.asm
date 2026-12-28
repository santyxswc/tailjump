; @file read.asm
; @brief Shellcode that opens two files and reads one of them.
; @details The first one says the name of the machine, and what the call returns
;          is ignored. The second one is the program itself, which is always
;          there. It exits with code 0 if it read all that it wanted.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.5.0
; @copyright Apache-2.0

bits 64
default rel

wanted          equ 64

; @brief Opens, reads and exits.
start:
        mov     eax, 2                  ; open
        lea     rdi, [hostname]
        xor     esi, esi                ; O_RDONLY
        syscall
        mov     eax, 257                ; openat
        mov     edi, -100               ; AT_FDCWD
        lea     rsi, [itself]
        mov     edx, 0o2000000          ; O_RDONLY | O_CLOEXEC
        syscall
        mov     edi, eax
        xor     eax, eax                ; read
        sub     rsp, wanted
        mov     rsi, rsp
        mov     edx, wanted
        syscall
        xor     edi, edi
        cmp     eax, wanted
        setne   dil
        mov     eax, 60                 ; exit
        syscall

hostname:       db "/etc/hostname", 0
itself:         db "/proc/self/exe", 0
