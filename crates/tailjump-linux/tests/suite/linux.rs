/*
 * @file linux.rs
 * @brief A program that has started and makes the system calls of a test.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief A program that has started and makes the system calls of a test.

use std::ops::ControlFlow;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::mem::{AddressSpace, Backing, Limits, Overlap, PageRange, Permissions};
use tailjump_elf::parse;
use tailjump_linux::binfmt::{Launch, Layout};
use tailjump_linux::effects::{Effect, Observer};
use tailjump_linux::exec::{ExecError, Program, Started, exec};
use tailjump_linux::process::{Call, Process};
use tailjump_linux::syscalls::{End, dispatch_with};

use crate::build::{BASE, RX, bytes, fixed, segment};

/// @brief `read`.
pub const READ: u64 = 0;
/// @brief `write`.
pub const WRITE: u64 = 1;
/// @brief `open`.
pub const OPEN: u64 = 2;
/// @brief `close`.
pub const CLOSE: u64 = 3;
/// @brief `lseek`.
pub const LSEEK: u64 = 8;
/// @brief `mmap`.
pub const MMAP: u64 = 9;
/// @brief `mprotect`.
pub const MPROTECT: u64 = 10;
/// @brief `munmap`.
pub const MUNMAP: u64 = 11;
/// @brief `brk`.
pub const BRK: u64 = 12;
/// @brief `pread64`.
pub const PREAD: u64 = 17;
/// @brief `msync`.
pub const MSYNC: u64 = 26;
/// @brief `ftruncate`.
pub const FTRUNCATE: u64 = 77;
/// @brief `readlink`.
pub const READLINK: u64 = 89;
/// @brief `openat`.
pub const OPENAT: u64 = 257;
/// @brief `memfd_create`.
pub const MEMFD: u64 = 319;

/// @brief A page.
pub const PAGE: u64 = 4096;

/// @brief Memory that the program can read and write, for the strings and the
/// buffers of the tests.
pub const SCRATCH: u64 = 0x5000_0000;

/// @brief Its size.
const SCRATCH_SIZE: u64 = 16 * PAGE;

/// @brief The path of the program.
pub const PATH: &[u8] = b"/home/user/program";

/// @brief Limits that only the tests about them reach.
pub const LIMITS: Limits = Limits {
    pages: 1024,
    mapping_size: u64::MAX,
    mappings: 256,
    object_size: u64::MAX,
    objects: 2048,
};

/// @brief A program that has started.
pub struct Linux {
    /// @brief Its registers.
    pub cpu: Cpu,
    /// @brief Its memory.
    pub space: AddressSpace,
    /// @brief The process.
    pub process: Process,
    /// @brief What the last call did to the memory.
    pub effects: Told,
    /// @brief Where the next string goes.
    next: u64,
}

/// @brief What a call told.
#[derive(Debug, Default)]
pub struct Told(pub Vec<Effect>);

impl Observer for Told {
    /// @brief Keeps a change.
    ///
    /// @param call The call.
    ///
    /// @param effect The change.
    fn observe(&mut self, call: &Call, effect: &Effect) {
        assert_eq!(call.instruction(), INSTRUCTION);
        self.0.push(*effect);
    }
}

/// @brief Address of the instruction of every call.
const INSTRUCTION: u64 = 0x40_1000;

/// @brief The file of the program.
///
/// @return The bytes.
pub fn program() -> Vec<u8> {
    fixed(&[segment(RX, 0, BASE, (0x1000, 0x1000))])
}

impl Linux {
    /// @brief Starts a program with some files and limits.
    ///
    /// @param files Path and contents of each file.
    ///
    /// @param limits What its memory can take.
    ///
    /// @return The program.
    ///
    /// @retval `Err(ExecError)` It does not start.
    pub fn start(files: &[(Vec<u8>, Vec<u8>)], limits: Limits) -> Result<Self, ExecError> {
        Self::start_in(Layout::default(), files, limits)
    }

    /// @brief Starts a program with some files and limits in a layout.
    ///
    /// @param layout The layout.
    ///
    /// @param files Path and contents of each file.
    ///
    /// @param limits What its memory can take.
    ///
    /// @return The program.
    ///
    /// @retval `Err(ExecError)` It does not start.
    pub fn start_in(
        layout: Layout,
        files: &[(Vec<u8>, Vec<u8>)],
        limits: Limits,
    ) -> Result<Self, ExecError> {
        let file = program();
        let started = exec(&Program {
            file: &file,
            elf: &parse(&file).expect("the file should be accepted"),
            launch: Launch {
                path: PATH,
                arguments: &[b"program".to_vec()],
                environment: &[],
                random: [7; 16],
            },
            files,
            layout,
            limits,
            output_limit: 1 << 20,
        })?;
        Ok(Self::of(started))
    }

    /// @brief Takes something that started, and gives it memory for its calls.
    ///
    /// @param started The program or the library.
    ///
    /// @return It.
    pub fn of(started: Started) -> Self {
        let mut space = started.space;
        let range = PageRange::new(SCRATCH, SCRATCH_SIZE).expect("whole pages");
        let access = Permissions::READ.union(Permissions::WRITE);
        space
            .map(range, access, Backing::Anonymous, Overlap::Refuse)
            .expect("it is free");
        Self {
            cpu: started.cpu,
            space,
            process: started.process,
            effects: Told::default(),
            next: SCRATCH,
        }
    }

    /// @brief Starts a program that has only itself.
    ///
    /// @return The program.
    pub fn new() -> Self {
        Self::start(&[], LIMITS).expect("it starts")
    }

    /// @brief Makes a system call.
    ///
    /// @param number Its number.
    ///
    /// @param arguments Its arguments. The rest are zero.
    ///
    /// @return What it returns: errors are negative.
    ///
    /// @retval `Err(End)` The program ends.
    pub fn try_call(&mut self, number: u64, arguments: &[u64]) -> Result<i64, End> {
        let Self { cpu, .. } = self;
        cpu.set_gpr(Gpr::Rax, number);
        let registers = [Gpr::Rdi, Gpr::Rsi, Gpr::Rdx, Gpr::R10, Gpr::R8, Gpr::R9];
        let arguments = arguments.iter().chain(std::iter::repeat(&0));
        for (register, value) in registers.into_iter().zip(arguments) {
            cpu.set_gpr(register, *value);
        }
        cpu.set_rip(INSTRUCTION + 2);
        self.effects.0.clear();
        let Self {
            cpu,
            space,
            process,
            effects,
            ..
        } = self;
        match dispatch_with(cpu, space, process, effects) {
            ControlFlow::Continue(()) => Ok(cpu.gpr(Gpr::Rax).cast_signed()),
            ControlFlow::Break(end) => Err(end),
        }
    }

    /// @brief Makes a system call that does not end the program.
    ///
    /// @param number Its number.
    ///
    /// @param arguments Its arguments.
    ///
    /// @return What it returns.
    pub fn call(&mut self, number: u64, arguments: &[u64]) -> i64 {
        self.try_call(number, arguments).expect("it continues")
    }

    /// @brief Makes several system calls and checks what each one returns.
    ///
    /// @param calls The number, the arguments and the result of each one.
    pub fn check(&mut self, calls: &[(u64, &[u64], i64)]) {
        for (index, (number, arguments, expected)) in calls.iter().enumerate() {
            let result = self.call(*number, arguments);
            assert_eq!(result, *expected, "{index}: {number} {arguments:x?}");
        }
    }

    /// @brief Puts a string in the memory of the program.
    ///
    /// @param text The string. A NUL goes after it.
    ///
    /// @return Its address.
    pub fn text(&mut self, text: &[u8]) -> u64 {
        let address = self.next;
        self.space.write(address, text).expect("there is room");
        let end = address + text.len() as u64;
        self.space.write(end, &[0]).expect("there is room");
        self.next = end + 1;
        address
    }

    /// @brief Reads memory of the program.
    ///
    /// @param address Where.
    ///
    /// @param size How much.
    ///
    /// @return The bytes.
    pub fn bytes(&self, address: u64, size: usize) -> Vec<u8> {
        bytes(&self.space, address, size)
    }

    /// @brief Reads numbers of 64 bits of the program.
    ///
    /// @param address Where.
    ///
    /// @return The numbers.
    pub fn words<const N: usize>(&self, address: u64) -> [u64; N] {
        let bytes = self.bytes(address, 8 * N);
        std::array::from_fn(|index| {
            let word = bytes[8 * index..].first_chunk().expect("eight bytes");
            u64::from_le_bytes(*word)
        })
    }

    /// @brief Puts numbers of 64 bits in the memory of the program.
    ///
    /// @param words The numbers.
    ///
    /// @return Their address.
    pub fn put(&mut self, words: &[u64]) -> u64 {
        let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        self.text(&bytes)
    }

    /// @brief The permissions of an address, as in `/proc/PID/maps`.
    ///
    /// @param address The address.
    ///
    /// @return The three letters, or nothing if it is not mapped.
    pub fn access(&self, address: u64) -> String {
        let mapping = self.space.mapping_at(address);
        mapping.map_or(String::new(), |it| it.permissions.to_string())
    }
}
