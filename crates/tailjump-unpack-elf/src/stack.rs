/*
 * @file stack.rs
 * @brief Recognizes the stack that Linux gives to a program that starts.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Recognizes the stack that Linux gives to a program that starts.

use alloc::vec::Vec;

use crate::memory::Memory;

/// @brief `AT_PHDR`: where the program headers are.
pub(crate) const AT_PHDR: u64 = 3;

/// @brief `AT_PAGESZ`: the size of a page. Linux always gives it.
const AT_PAGESZ: u64 = 6;

/// @brief `AT_BASE`: where the dynamic linker is.
pub(crate) const AT_BASE: u64 = 7;

/// @brief `AT_ENTRY`: where the program starts.
pub(crate) const AT_ENTRY: u64 = 9;

/// @brief Most words that are read. A program with more arguments and variables
/// than that is not recognized.
const MOST_WORDS: u64 = 4096;

/// @brief Most entries of the auxiliary vector. Linux gives about 20.
const MOST_ENTRIES: usize = 64;

/// @brief What the stack of a program has when it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartStack {
    /// @brief The number of arguments.
    pub arguments: u64,
    /// @brief The auxiliary vector, without the entry that ends it.
    pub auxiliary: Vec<(u64, u64)>,
}

impl StartStack {
    /// @brief Gives a value of the auxiliary vector.
    ///
    /// @param kind The type of the entry.
    ///
    /// @return The first value, or `None` if there is none.
    #[must_use]
    pub fn value(&self, kind: u64) -> Option<u64> {
        self.auxiliary
            .iter()
            .find(|(found, _)| *found == kind)
            .map(|(_, value)| *value)
    }

    /// @brief Reads the stack.
    ///
    /// The layout is that of `create_elf_tables` (`fs/binfmt_elf.c`, v6.18):
    /// the number of arguments, their addresses and a zero, the addresses of
    /// the variables and a zero, and the auxiliary vector.
    ///
    /// @param memory The memory.
    ///
    /// @param pointer The value of RSP.
    ///
    /// @return What it has, or `None` if something is not as a program expects.
    pub(crate) fn read(memory: &impl Memory, pointer: u64) -> Option<Self> {
        // Linux aligns it to 16. A packer that moves it may not.
        if pointer & 7 != 0 {
            return None;
        }
        let mut words = (0..MOST_WORDS).map(|index| {
            let address = pointer.checked_add(index.checked_mul(8)?)?;
            memory.word(address)
        });
        let mut next = || words.next().flatten();
        let arguments = next()?;
        for _ in 0..arguments {
            check_pointer(memory, next()?)?;
        }
        if next()? != 0 {
            return None;
        }
        loop {
            match next()? {
                0 => break,
                variable => check_pointer(memory, variable)?,
            }
        }
        let mut auxiliary = Vec::new();
        loop {
            let (kind, value) = (next()?, next()?);
            if kind == 0 {
                break;
            }
            if auxiliary.len() == MOST_ENTRIES {
                return None;
            }
            auxiliary.push((kind, value));
        }
        let stack = Self {
            arguments,
            auxiliary,
        };
        (stack.value(AT_PAGESZ) == Some(4096)).then_some(stack)
    }
}

/// @brief Checks that a string can be at an address.
///
/// @param memory The memory.
///
/// @param address The address.
///
/// @return `None` if nothing is there.
fn check_pointer(memory: &impl Memory, address: u64) -> Option<()> {
    memory.read(address, &mut [0])
}
