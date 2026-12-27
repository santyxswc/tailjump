/*
 * @file programs.rs
 * @brief Small programs, assembled by hand.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Small programs, assembled by hand.
//!
//! They can be at any address, set every register they use and write to the two
//! pages at `DATA` of `state`. All of them end in a system call.

/// @brief Adds the numbers from 200 to 1. The result is in EAX if it was zero.
///
/// @return The code.
pub fn counting_loop() -> Vec<u8> {
    vec![
        0xb9, 200, 0, 0, 0, // mov ecx, 200
        0x01, 0xc8, // add eax, ecx
        0xff, 0xc9, // dec ecx
        0x75, 0xfa, // jne to add
        0x0f, 0x05, // syscall
    ]
}

/// @brief Copies its first 100 bytes, and what follows them, to `DATA`.
///
/// @return The code.
pub fn copy() -> Vec<u8> {
    vec![
        0x48, 0x8d, 0x35, 0xf9, 0xff, 0xff, 0xff, // lea rsi, [rip-7]
        0xbf, 0, 0, 0x50, 0, // mov edi, 0x500000
        0xb9, 100, 0, 0, 0, // mov ecx, 100
        0xf3, 0xa4, // rep movsb
        0x0f, 0x05, // syscall
    ]
}

/// @brief Increments the operand of an instruction that it has just executed,
/// and executes it again. EAX ends with 1 + 2 + 3 + 4 + 5.
///
/// @return The code.
pub fn patches_what_it_executed() -> Vec<u8> {
    vec![
        0xb9, 5, 0, 0, 0, // mov ecx, 5
        0x31, 0xc0, // xor eax, eax
        0x83, 0xc0, 1, // add eax, 1
        0xfe, 0x05, 0xf9, 0xff, 0xff, 0xff, // inc byte ptr [rip-7]: that 1
        0xff, 0xc9, // dec ecx
        0x75, 0xf3, // jne to add
        0x0f, 0x05, // syscall
    ]
}

/// @brief Writes the operand of the next instruction, three times. EDX ends with
/// 3 + 2 + 1.
///
/// @return The code.
pub fn patches_what_comes_next() -> Vec<u8> {
    vec![
        0xb9, 3, 0, 0, 0, // mov ecx, 3
        0x31, 0xd2, // xor edx, edx
        0x31, 0xc0, // xor eax, eax
        0x88, 0x0d, 1, 0, 0, 0, // mov [rip+1], cl: the 0 of the next one
        0xb0, 0, // mov al, 0
        0x01, 0xc2, // add edx, eax
        0xff, 0xc9, // dec ecx
        0x75, 0xf2, // jne to mov [rip+1]
        0x0f, 0x05, // syscall
    ]
}

/// @brief Fills with `nop` a range where the filling instruction is. It loses
/// its prefix in the third iteration, and stores once more without it.
///
/// @return The code.
pub fn overwrites_itself_while_repeating() -> Vec<u8> {
    vec![
        0x48, 0x8d, 0x3d, 5, 0, 0, 0, // lea rdi, [rip+5]: the mov al
        0xb9, 16, 0, 0, 0, // mov ecx, 16
        0xb0, 0x90, // mov al, 0x90
        0xf3, 0xaa, // rep stosb
        0x0f, 0x05, // syscall
    ]
}

/// @brief Decrypts the block that follows and jumps to it, like the stub of a
/// packer. The block calls a function, and EAX ends with 43.
///
/// @return The code.
pub fn decryptor() -> Vec<u8> {
    const KEY: u8 = 0x5a;
    let block = [
        0xbc, 0, 0x10, 0x50, 0, // mov esp, 0x501000
        0xb8, 42, 0, 0, 0, // mov eax, 42
        0xe8, 2, 0, 0, 0, // call to inc
        0x0f, 0x05, // syscall
        0xff, 0xc0, // inc eax
        0xc3, // ret
    ];
    let mut code = vec![
        0x48, 0x8d, 0x35, 16, 0, 0, 0, // lea rsi, [rip+16]: the block
        0xb9, 20, 0, 0, 0, // mov ecx, 20: its size
        0x80, 0x74, 0x0e, 0xff, KEY, // xor byte ptr [rsi+rcx-1], KEY
        0xff, 0xc9, // dec ecx
        0x75, 0xf7, // jne to xor
        0xff, 0xe6, // jmp rsi
    ];
    code.extend(block.map(|byte| byte ^ KEY));
    code
}

/// @brief All of them.
///
/// @return A name and the code of each one.
pub fn all() -> [(&'static str, Vec<u8>); 6] {
    [
        ("counting-loop", counting_loop()),
        ("copy", copy()),
        ("patches-what-it-executed", patches_what_it_executed()),
        ("patches-what-comes-next", patches_what_comes_next()),
        (
            "overwrites-itself-while-repeating",
            overwrites_itself_while_repeating(),
        ),
        ("decryptor", decryptor()),
    ]
}
