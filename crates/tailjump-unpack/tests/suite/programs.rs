/*
 * @file programs.rs
 * @brief Pieces of machine code, and the programs made of them.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Pieces of machine code, and the programs made of them.

use crate::kernel;
use crate::machine::CODE;

/// @brief Where the programs put what they generate.
pub const TARGET: u32 = 0x50_0000;

/// @brief Another place, not in the page of the first one.
pub const OTHER: u32 = 0x50_2000;

/// @brief A program that is written from the start to the end.
#[derive(Debug, Clone, Default)]
pub struct Code(pub Vec<u8>);

impl Code {
    /// @brief Adds bytes.
    ///
    /// @param bytes The bytes.
    ///
    /// @return The program.
    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend(bytes);
        self
    }

    /// @brief Adds an instruction that ends in a 32-bit number.
    ///
    /// @param opcode What is before the number.
    ///
    /// @param value The number.
    ///
    /// @return The program.
    fn with(self, opcode: &[u8], value: u32) -> Self {
        self.raw(opcode).raw(&value.to_le_bytes())
    }

    /// @brief Adds a system call.
    ///
    /// @param call Its number.
    ///
    /// @param first The first argument.
    ///
    /// @param second The second one.
    ///
    /// @return The program.
    pub fn call(self, call: u32, first: u32, second: u32) -> Self {
        self.with(&[0xbf], first) // mov edi, first
            .with(&[0xbe], second) // mov esi, second
            .with(&[0xb8], call) // mov eax, call
            .raw(&[0x0f, 0x05]) // syscall
    }

    /// @brief Adds the end of the program.
    ///
    /// @param code What it says.
    ///
    /// @return The program.
    pub fn exit(self, code: u32) -> Self {
        self.call(kernel::EXIT, code, 0)
    }

    /// @brief Adds a copy of bytes that are in the program: a jump over them,
    /// and a `rep movsb`.
    ///
    /// @param bytes The bytes.
    ///
    /// @param target Where they go.
    ///
    /// @return The program.
    pub fn put(self, bytes: &[u8], target: u32) -> Self {
        let size = u32::try_from(bytes.len()).expect("small");
        self.with(&[0xe9], size) // jmp over
            .raw(bytes)
            .with(&[0xb9], size) // mov ecx, size
            // lea rsi, [rip - size - 5 - 7]
            .with(&[0x48, 0x8d, 0x35], (size + 12).wrapping_neg())
            .with(&[0xbf], target) // mov edi, target
            .raw(&[0xf3, 0xa4]) // rep movsb
    }

    /// @brief Adds an indirect jump.
    ///
    /// @param target Where it goes.
    ///
    /// @return The program.
    pub fn jump(self, target: u32) -> Self {
        self.with(&[0xb8], target).raw(&[0xff, 0xe0]) // mov eax, target; jmp rax
    }

    /// @brief Adds an indirect call.
    ///
    /// @param target Where it goes.
    ///
    /// @return The program.
    pub fn enter(self, target: u32) -> Self {
        self.with(&[0xb8], target).raw(&[0xff, 0xd0]) // mov eax, target; call rax
    }

    /// @brief Adds a conditional branch that is always taken.
    ///
    /// @param from Address where the program is.
    ///
    /// @param target Where it goes.
    ///
    /// @return The program.
    pub fn branch(self, from: u32, target: u32) -> Self {
        let size = u32::try_from(self.0.len()).expect("small") + 8;
        let distance = target.wrapping_sub(from + size);
        // xor eax, eax; jz target
        self.raw(&[0x31, 0xc0]).with(&[0x0f, 0x84], distance)
    }

    /// @brief Adds instructions that do nothing.
    ///
    /// @param count How many.
    ///
    /// @return The program.
    pub fn nops(self, count: usize) -> Self {
        self.raw(&vec![0x90; count])
    }
}

/// @brief An empty program.
///
/// @return It.
pub fn code() -> Code {
    Code::default()
}

/// @brief A hidden program that ends with code 7. It is longer than a
/// trampoline.
///
/// @return It.
pub fn hidden() -> Vec<u8> {
    code().nops(20).exit(7).0
}

/// @brief Copies the hidden program and jumps to it.
///
/// @return The program.
pub fn one_layer() -> Vec<u8> {
    code().put(&hidden(), TARGET).jump(TARGET).0
}

/// @brief Copies the hidden program and goes to it with a conditional branch
/// that is always taken.
///
/// @return The program.
pub fn by_branch() -> Vec<u8> {
    let from = u32::try_from(CODE).expect("small");
    code().put(&hidden(), TARGET).branch(from, TARGET).0
}

/// @brief The same with a layer in between.
///
/// @return The program.
pub fn two_layers() -> Vec<u8> {
    let second = code().put(&hidden(), OTHER).jump(OTHER).0;
    code().put(&second, TARGET).jump(TARGET).0
}

/// @brief Reaches the hidden program through code that unmaps who wrote it. The
/// hidden program cannot be written then.
///
/// @return The program.
pub fn unmapped() -> Vec<u8> {
    let size = 4096;
    let last = code()
        .call(kernel::UNMAP, u32::try_from(CODE).expect("small"), size)
        .jump(TARGET)
        .0;
    code()
        .put(&hidden(), TARGET)
        .put(&last, OTHER)
        .call(kernel::SEAL, TARGET, size)
        .jump(OTHER)
        .0
}

/// @brief Writes a function that only returns and calls it, many times.
///
/// @param times How many.
///
/// @return The program.
pub fn functions(times: u32) -> Vec<u8> {
    code()
        .with(&[0xbb], times) // mov ebx, times
        // again: mov byte [TARGET], 0xc3; mov eax, TARGET; call rax
        .with(&[0xc6, 0x04, 0x25], TARGET)
        .raw(&[0xc3])
        .enter(TARGET)
        // dec ebx; jne again
        .raw(&[0xff, 0xcb, 0x75, 0xed])
        .exit(0)
        .0
}

/// @brief Code that copies itself 64 bytes ahead and goes there, without end.
///
/// @return The program.
pub fn endless_layers() -> Vec<u8> {
    code()
        .raw(&[0x48, 0x8d, 0x35, 0xf9, 0xff, 0xff, 0xff]) // lea rsi, [rip - 7]
        .raw(&[0x48, 0x8d, 0x7e, 0x40]) // lea rdi, [rsi + 64]
        .raw(&[0x48, 0x89, 0xfb]) // mov rbx, rdi
        .with(&[0xb9], 64) // mov ecx, 64
        .raw(&[0xf3, 0xa4, 0xff, 0xe3]) // rep movsb; jmp rbx
        .0
}

/// @brief Runs two pieces of a program, and the packer in between.
///
/// @param second Where the second piece goes. If it is [`TARGET`] it takes the
/// place of the first one.
///
/// @return The program.
pub fn in_pieces(second: u32) -> Vec<u8> {
    // The start is a jump over the rest of the packer, which is at a known
    // address then.
    let back = u32::try_from(CODE).expect("small") + 5;
    let first = code().nops(20).jump(back).0;
    let rest = code().put(&hidden(), second).jump(second).0;
    let size = u32::try_from(rest.len()).expect("small");
    code()
        .with(&[0xe9], size)
        .raw(&rest)
        .put(&first, TARGET)
        .jump(TARGET)
        .0
}

/// @brief Runs a program that calls the packer once when it has started.
///
/// @return The program.
pub fn with_help() -> Vec<u8> {
    let help = u32::try_from(CODE).expect("small") + 5;
    let first = code().nops(20).enter(help).exit(7).0;
    code()
        .raw(&[0xe9, 1, 0, 0, 0, 0xc3]) // jmp over; ret
        .put(&first, TARGET)
        .jump(TARGET)
        .0
}

/// @brief The programs, for whoever wants all of them.
///
/// @return Them.
pub fn all() -> Vec<Vec<u8>> {
    let copy = code().put(&endless_layers(), TARGET).jump(TARGET).0;
    vec![
        one_layer(),
        two_layers(),
        unmapped(),
        functions(20),
        copy,
        in_pieces(OTHER),
        in_pieces(TARGET),
        with_help(),
        by_branch(),
    ]
}
