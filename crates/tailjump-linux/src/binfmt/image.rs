/*
 * @file image.rs
 * @brief What is known about a file once it is in memory.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What is known about a file once it is in memory.

use alloc::vec::Vec;

use tailjump_core::mem::{Mapping, ObjectId};

/// @brief Two addresses that the kernel records about an image.
///
/// They are not always the ends of something. The kernel computes them with
/// 64-bit values that wrap, and without a segment that counts the start is
/// `u64::MAX` or 0 plus the bias.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Extent {
    /// @brief The first one.
    pub start: u64,
    /// @brief The second one.
    pub end: u64,
}

/// @brief A mapping that a segment caused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Part {
    /// @brief Index of the program header.
    pub segment: usize,
    /// @brief What was mapped. It is private over the file for the contents,
    /// and anonymous for the zeros after them.
    pub mapping: Mapping,
}

/// @brief A file that is in memory, ready for the interpreter and the stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// @brief The object with the content of the file. The caller holds it once
    /// and can release it: the mappings keep it alive.
    pub file: ObjectId,
    /// @brief What was added to every address of the file. It wraps.
    pub load_bias: u64,
    /// @brief `AT_ENTRY`: the entry point of the program. The process starts
    /// here only if there is no interpreter.
    pub entry: u64,
    /// @brief `AT_PHDR`: where the program headers are. If no segment has
    /// them it is the load bias, as in the kernel, and means nothing.
    pub program_headers: u64,
    /// @brief `mm->start_code` and `mm->end_code`: the lowest address of the
    /// executable segments and the highest end of their contents.
    pub code: Extent,
    /// @brief `mm->start_data` and `mm->end_data`: the highest address of all
    /// the segments and the highest end of their contents.
    pub data: Extent,
    /// @brief `mm->start_brk`, where the heap starts.
    pub program_break: u64,
    /// @brief Whether the stack is executable: the last `PT_GNU_STACK` asks
    /// for it. Without one it is not.
    pub executable_stack: bool,
    /// @brief Path of the interpreter, without its NUL. The bytes are hostile.
    /// The interpreter has not been loaded.
    pub interpreter: Option<Vec<u8>>,
    /// @brief The mappings in the order in which they were made. If two of them
    /// overlap, the later one replaced a part of the earlier one.
    pub parts: Vec<Part>,
}
