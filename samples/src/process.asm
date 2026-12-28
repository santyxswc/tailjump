; @file process.asm
; @brief Static program without libc that makes the system calls of a C library,
;        about the process, its signals, the time and the network, many of them
;        wrong, and prints what each one returns.
; @details As calls.asm. The table does not have what depends on the machine or
;          on the user, such as where addresses of 47 bits end or how much
;          memory a mapping can ask for.
; @author Santiago Caicedo
; @date 2026-12-27
; @since 0.5.0
; @copyright Apache-2.0

; Numbers of the system calls.
WRITE           equ 1
OPEN            equ 2
CLOSE           equ 3
FSTAT           equ 5
LSEEK           equ 8
MMAP            equ 9
SIGACTION       equ 13
SIGPROCMASK     equ 14
IOCTL           equ 16
PREAD           equ 17
READV           equ 19
WRITEV          equ 20
MREMAP          equ 25
NANOSLEEP       equ 35
GETPID          equ 39
SOCKET          equ 41
CONNECT         equ 42
SENDTO          equ 44
UNAME           equ 63
FTRUNCATE       equ 77
GETTIMEOFDAY    equ 96
GETRLIMIT       equ 97
GETUID          equ 102
GETGID          equ 104
GETEUID         equ 107
GETEGID         equ 108
GETPPID         equ 110
ARCH_PRCTL      equ 158
GETTID          equ 186
TIME            equ 201
SET_TID         equ 218
CLOCK_GETTIME   equ 228
CLOCK_NANOSLEEP equ 230
READLINKAT      equ 267
ROBUST_LIST     equ 273
PRLIMIT         equ 302
GETRANDOM       equ 318
MEMFD           equ 319

; Protections and flags of mmap.
RW              equ 3
FIXED           equ 0x12
ANON            equ 0x20

; Addresses where nothing is mapped at the start.
A               equ 0x10000000
B               equ 0x20000000
C               equ 0x30000000
PAGE            equ 0x1000
; Too much for page tables of four levels and for those of five.
BEYOND          equ 1 << 56

%include "rows.inc"

section .data

table:
        ; arch_prctl: the bases, and the addresses that are not valid
        row VALUE, ARCH_PRCTL, 0x1002, buffer
        row VALUE, ARCH_PRCTL, 0x1003, A
        row VALUE, MMAP, A, 3 * PAGE, RW, FIXED | ANON, -1, 0
        row VALUE, ARCH_PRCTL, 0x1002, 0x123456789
        row VALUE, ARCH_PRCTL, 0x1003, A
        row PEEK, A
        row VALUE, ARCH_PRCTL, 0x1002, BEYOND
        row VALUE, ARCH_PRCTL, 0x1002, 0x7fffffffefff
        row VALUE, ARCH_PRCTL, 0x1002, -1
        row VALUE, ARCH_PRCTL, 0x1003, A
        row PEEK, A
        row VALUE, ARCH_PRCTL, 0x1001, 0x4321
        row VALUE, ARCH_PRCTL, 0x1001, 0x8000000000000000
        row VALUE, ARCH_PRCTL, 0x1004, A
        row PEEK, A
        row VALUE, ARCH_PRCTL, 0x1004, 8
        row VALUE, ARCH_PRCTL, 0, A
        row VALUE, ARCH_PRCTL, 0x1005, A
        row VALUE, ARCH_PRCTL, 0x3001, A
        ; who it is
        row SUCCESS, SET_TID, 0
        row SUCCESS, GETPID
        row SUCCESS, GETPPID
        row SUCCESS, GETTID
        row SUCCESS, GETUID
        row SUCCESS, GETGID
        row SUCCESS, GETEUID
        row SUCCESS, GETEGID
        row VALUE, ROBUST_LIST, 0, 24
        row VALUE, ROBUST_LIST, 0, 23
        row VALUE, UNAME, buffer
        row PEEK, buffer
        row PEEK, buffer + 4 * 65
        row VALUE, UNAME, 8
        ; the signals
        row VALUE, SIGACTION, 10, action, 0, 8
        row VALUE, SIGACTION, 10, 0, buffer, 8
        row PEEK, buffer
        row PEEK, buffer + 8
        row PEEK, buffer + 16
        row PEEK, buffer + 24
        row VALUE, SIGACTION, 64, action, buffer, 8
        row PEEK, buffer
        row VALUE, SIGACTION, 9, action, 0, 8
        row VALUE, SIGACTION, 19, action, 0, 8
        row VALUE, SIGACTION, 9, 0, buffer, 8
        row VALUE, SIGACTION, 0, 0, buffer, 8
        row VALUE, SIGACTION, 65, 0, buffer, 8
        row VALUE, SIGACTION, -1, action, 0, 8
        row VALUE, SIGACTION, 10, action, 0, 4
        row VALUE, SIGACTION, 10, 8, 0, 8
        row VALUE, SIGACTION, 65, 8, 0, 8
        row VALUE, SIGACTION, 10, 0, 8, 8
        row VALUE, SIGPROCMASK, 0, all, 0, 8
        row VALUE, SIGPROCMASK, 9, 0, buffer, 8
        row PEEK, buffer
        row VALUE, SIGPROCMASK, 1, some, buffer, 8
        row PEEK, buffer
        row VALUE, SIGPROCMASK, 2, some, buffer, 8
        row PEEK, buffer
        row VALUE, SIGPROCMASK, 0, 0, buffer, 8
        row PEEK, buffer
        row VALUE, SIGPROCMASK, 3, some, buffer, 8
        row VALUE, SIGPROCMASK, 0, some, buffer, 16
        row VALUE, SIGPROCMASK, 0, 8, buffer, 8
        row VALUE, SIGPROCMASK, 0, 0, 8, 8
        ; the limits
        row VALUE, GETRLIMIT, 3, 8
        row VALUE, GETRLIMIT, 16, buffer
        row VALUE, PRLIMIT, 0, 4, none, 0
        row VALUE, PRLIMIT, 0, 4, 0, buffer
        row PEEK, buffer
        row PEEK, buffer + 8
        row VALUE, PRLIMIT, 0, 4, all, 0
        row VALUE, PRLIMIT, 0, 4, wrong_limit, 0
        row VALUE, PRLIMIT, 0, 16, 0, buffer
        row VALUE, PRLIMIT, 0, 16, 8, buffer
        row VALUE, PRLIMIT, 0x7ffffff0, 4, 0, buffer
        row VALUE, PRLIMIT, 0, 4, 0, 8
        ; the time
        row VALUE, CLOCK_GETTIME, 0, buffer
        row VALUE, CLOCK_GETTIME, 1, buffer
        row VALUE, CLOCK_GETTIME, 2, buffer
        row VALUE, CLOCK_GETTIME, 3, buffer
        row VALUE, CLOCK_GETTIME, 4, buffer
        row VALUE, CLOCK_GETTIME, 5, buffer
        row VALUE, CLOCK_GETTIME, 6, buffer
        row VALUE, CLOCK_GETTIME, 7, buffer
        row VALUE, CLOCK_GETTIME, 11, buffer
        row VALUE, CLOCK_GETTIME, 10, buffer
        row VALUE, CLOCK_GETTIME, 12, buffer
        row VALUE, CLOCK_GETTIME, 99, 8
        row VALUE, CLOCK_GETTIME, 0, 8
        row VALUE, GETTIMEOFDAY, buffer, buffer
        row VALUE, GETTIMEOFDAY, 0, 0
        row VALUE, GETTIMEOFDAY, 8, 0
        row VALUE, GETTIMEOFDAY, 0, 8
        row SUCCESS, TIME, buffer
        row VALUE, TIME, 8
        row VALUE, NANOSLEEP, nap, 0
        row VALUE, NANOSLEEP, nap, 8
        row VALUE, NANOSLEEP, long_nap, 0
        row VALUE, NANOSLEEP, all, 0
        row VALUE, NANOSLEEP, 8, 0
        row VALUE, CLOCK_NANOSLEEP, 1, 0, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 0, 1, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 7, 1, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 11, 1, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 1, 0, long_nap, 0
        row VALUE, CLOCK_NANOSLEEP, 1, 0, 8, 0
        row VALUE, CLOCK_NANOSLEEP, 3, 0, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 4, 0, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 5, 0, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 6, 0, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 10, 0, nap, 0
        row VALUE, CLOCK_NANOSLEEP, 99, 0, 8, 0
        ; random bytes, the last ones up to where the memory ends
        row VALUE, GETRANDOM, buffer, 300, 0
        row VALUE, GETRANDOM, buffer, 0, 1
        row VALUE, GETRANDOM, buffer, 8, 8
        row VALUE, GETRANDOM, buffer, 8, 6
        row VALUE, GETRANDOM, 8, 8, 0
        row VALUE, GETRANDOM, A + 3 * PAGE - 10, 100, 0
        row VALUE, GETRANDOM, -8, 100, 0
        ; the outputs are not terminals here
        row VALUE, IOCTL, 1, 0x5401, buffer
        row VALUE, IOCTL, 1, 0x5413, buffer
        row VALUE, IOCTL, 2, 0x5413, 8
        row VALUE, IOCTL, 0, 0x5401, buffer
        row VALUE, IOCTL, 99, 0x5401, buffer
        row VALUE, IOCTL, 0, 0x5451, 0
        row VALUE, IOCTL, 0, 0x5450, 0
        row VALUE, IOCTL, 1, 0x5421, 8
        row VALUE, IOCTL, 1, 0x5421, none
        ; a memfd, descriptor 3, with several buffers
        row VALUE, MEMFD, empty, 0
        row VALUE, WRITEV, 3, two_parts, 2
        row VALUE, WRITEV, 3, two_parts, 0
        row VALUE, WRITEV, 3, two_parts, -1
        row VALUE, WRITEV, 3, two_parts, 1025
        row VALUE, WRITEV, 3, 8, 1
        row VALUE, WRITEV, 3, second_is_wrong, 2
        row VALUE, WRITEV, 3, first_is_wrong, 2
        row VALUE, WRITEV, 3, negative, 2
        row VALUE, WRITEV, 3, too_high, 2
        row VALUE, WRITEV, 0x63, 8, -1
        row VALUE, WRITEV, 1, two_parts, 2
        row VALUE, FSTAT, 3, buffer
        row PEEK, buffer + 40
        row PEEK, buffer + 48
        row PEEK, buffer + 56
        row PEEK, buffer + 64
        row VALUE, FSTAT, 3, 8
        row VALUE, FSTAT, 99, 8
        row VALUE, FSTAT, 1, buffer
        row PEEK, buffer + 48
        row VALUE, LSEEK, 3, 0, 0
        row VALUE, READV, 3, into_two, 2
        row PEEK, A
        row PEEK, A + 100
        row VALUE, READV, 3, into_two, 2
        row VALUE, READV, 3, into_two, 0
        row VALUE, READV, 1, 8, 1
        row VALUE, READV, 99, into_two, 2
        row VALUE, IOCTL, 3, 0x5401, buffer
        row VALUE, CLOSE, 3
        ; mremap: in its place, over what follows, and somewhere else
        row VALUE, PREAD, 3, A, 8, 0
        row VALUE, GETRLIMIT, 4, A + 2 * PAGE
        row VALUE, MREMAP, A + 1, PAGE, PAGE, 1
        row VALUE, MREMAP, A, PAGE, 0, 1
        row VALUE, MREMAP, A, PAGE, PAGE, 8
        row VALUE, MREMAP, A, PAGE, PAGE, 2, C
        row VALUE, MREMAP, A, 0, PAGE, 1
        row VALUE, MREMAP, B, PAGE, 2 * PAGE, 1
        row VALUE, MREMAP, B, PAGE, PAGE, 1
        row VALUE, MREMAP, A, 4 * PAGE, 5 * PAGE, 1
        row VALUE, MREMAP, A, 3 * PAGE, 3 * PAGE, 0
        row VALUE, MREMAP, A, 3 * PAGE, 2 * PAGE + 1, 0
        row VALUE, MREMAP, A, 3 * PAGE, 2 * PAGE, 0
        row VALUE, GETRANDOM, A + 2 * PAGE, 1, 0
        row VALUE, MREMAP, A, 2 * PAGE, 4 * PAGE, 0
        row PEEK, A + 3 * PAGE
        row VALUE, MMAP, A + 4 * PAGE, PAGE, 1, FIXED | ANON, -1, 0
        row VALUE, MREMAP, A, 4 * PAGE, 5 * PAGE, 0
        row VALUE, MREMAP, A, PAGE, 2 * PAGE, 0
        row SUCCESS, MREMAP, A, 4 * PAGE, 5 * PAGE, 1
        row VALUE, GETRANDOM, A, 1, 0
        ; links
        row VALUE, READLINKAT, -100, own, buffer, 1
        row VALUE, READLINKAT, 99, own, buffer, 1
        row VALUE, READLINKAT, 99, empty, buffer, 1
        row VALUE, READLINKAT, 99, name, buffer, 1
        row VALUE, READLINKAT, -100, empty, buffer, 1
        row VALUE, READLINKAT, -100, own, buffer, 0
        row VALUE, READLINKAT, -100, 8, buffer, 1
        ; the network, which is not there
        row VALUE, SOCKET, 2, 1, 0
        row VALUE, SOCKET, 2, 0x80802, 17
        row VALUE, SOCKET, 10, 1, 6
        row VALUE, SOCKET, 1, 1, 0
        row VALUE, SOCKET, 1, 2, 0
        row VALUE, SOCKET, 2, 3, 1
        row VALUE, SOCKET, 2, 3, 0
        row VALUE, SOCKET, 2, 1, 17
        row VALUE, SOCKET, 2, 5, 0
        row VALUE, SOCKET, 2, 0x11, 0
        row VALUE, SOCKET, 2, 9, 0
        row VALUE, SOCKET, 1, 4, 0
        row VALUE, SOCKET, 1, 1, 6
        row VALUE, CONNECT, 3, inet, 16
        row VALUE, CONNECT, 4, inet, 16
        row VALUE, CONNECT, 3, itself, 16
        row VALUE, CONNECT, 3, inet, 15
        row VALUE, CONNECT, 3, inet, 129
        row VALUE, CONNECT, 3, inet, -1
        row VALUE, CONNECT, 3, 8, 16
        row VALUE, CONNECT, 3, inet6, 28
        row VALUE, CONNECT, 5, inet6, 28
        row VALUE, CONNECT, 5, inet6, 23
        row VALUE, CONNECT, 4, none, 16
        row VALUE, CONNECT, 6, local, 12
        row VALUE, CONNECT, 6, unnamed, 12
        row VALUE, CONNECT, 6, local, 2
        row VALUE, CONNECT, 6, inet, 16
        row VALUE, CONNECT, 1, inet, 16
        row VALUE, CONNECT, 99, inet, 16
        row VALUE, SENDTO, 4, buffer, 4, 0, inet, 16
        row VALUE, SENDTO, 4, buffer, 4, 0, 0, 0
        row VALUE, SENDTO, 4, buffer, 4, 0, inet6, 28
        row VALUE, SENDTO, 7, buffer, 4, 0, local, 12
        row VALUE, SENDTO, 7, buffer, 4, 0, 0, 0
        row VALUE, SENDTO, 3, buffer, 4, 0x4000, 0, 0
        row VALUE, SENDTO, 3, buffer, 4, 0x4000, inet, 16
        row VALUE, SENDTO, 1, buffer, 4, 0, 0, 0
        row VALUE, SENDTO, 4, -8, 4, 0, 0, 0
        row VALUE, WRITE, 4, buffer, 4
        row VALUE, LSEEK, 3, 0, 0
        row VALUE, PREAD, 3, buffer, 1, 0
        row VALUE, FTRUNCATE, 3, 0
        row VALUE, IOCTL, 3, 0x5401, buffer
        row VALUE, MMAP, B, PAGE, 1, 2, 4, 0
        row VALUE, READV, 3, into_two, 2
        row VALUE, FSTAT, 3, buffer
        row PEEK, buffer + 48
        row VALUE, CLOSE, 3
        row VALUE, CLOSE, 3
table_end:

; A handler, flags of which one does not exist, a function and a mask.
action:         dq 0x1234, 0x14000404, 0x5678, -1
all:            dq -1, -1
some:           dq 0x100000000000000f
none:           dq 0, 0
wrong_limit:    dq 1, 0
; A thousandth of a second.
nap:            dq 0, 1000000
long_nap:       dq 0, 1000000000
two_parts:      dq text, 6, text + 6, 6
second_is_wrong:
                dq text, 6, 8, 6
first_is_wrong: dq 8, 6, text, 6
negative:       dq text, 6, text, -1
too_high:       dq text, 6, -4096, 6
into_two:       dq A, 8, A + 100, 8
text:           db "two parts,", 10, 10
own:            db "/proc/self/exe", 0
name:           db "name"
empty:          db 0

; 127.0.0.1, port 1
itself:         db 2, 0, 0, 1, 127, 0, 0, 1
                dq 0
; 10.0.0.1, port 80
inet:           db 2, 0, 0, 80, 10, 0, 0, 1
                times 8 db 0
; 2001:db8::1, port 80
inet6:          db 10, 0, 0, 80, 0, 0, 0, 0, 0x20, 0x01, 0x0d, 0xb8
                times 11 db 0
                db 1, 0, 0, 0, 0
local:          db 1, 0, "/nowhere", 0, 0
unnamed:        db 1, 0, 0, "nowhere", 0, 0

section .bss

buffer:         resb 4096
