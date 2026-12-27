/*
 * @file binfmt.rs
 * @brief Maps an ELF file into memory as execve does.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Maps an ELF file into memory as `execve` does.
//!
//! [`load`] is the mapping loop of `load_elf_binary` (`fs/binfmt_elf.c`,
//! v6.18). The kernel makes the stack before that loop and fills it after it:
//! [`map_stack`] and [`fill_stack`]. It also loads the interpreter, which is not
//! here.
//!
//! The addresses are those of a process without address randomization
//! (`personality(ADDR_NO_RANDOMIZE)`), so the same file always gives the same
//! memory. A [`Layout`] has the numbers that decide them.
//!
//! ```
//! use tailjump_core::mem::{AddressSpace, Limits};
//! use tailjump_elf::{Header, Segment, parse};
//! use tailjump_linux::binfmt::{Layout, load};
//!
//! // A position-independent program of one segment: headers and `ret`.
//! let header = Header { e_type: Header::ET_DYN, e_entry: 120, e_phnum: 1, ..Header::default() };
//! let code = Segment { p_type: 1, p_flags: 5, p_filesz: 121, p_memsz: 121, ..Segment::default() };
//! let file = [&header.to_bytes()[..], &code.to_bytes(), &[0xc3]].concat();
//!
//! let layout = Layout::default();
//! let limits = Limits {
//!     pages: 1024,
//!     mapping_size: 1 << 40,
//!     mappings: 100,
//!     object_size: 1 << 20,
//!     objects: 10,
//! };
//! let mut space = AddressSpace::new(layout.bounds().ok_or("no usable address")?, limits);
//! let image = load(&file, &parse(&file)?, &mut space, &layout)?;
//!
//! assert_eq!(image.load_bias, 0x7fff_f7ff_e000);
//! let mut instruction = [0];
//! space.fetch(image.entry, &mut instruction)?;
//! assert_eq!(instruction, [0xc3]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod error;
mod image;
mod layout;
mod loader;
mod stack;

pub use error::LoadError;
pub use image::{Extent, Image, Part};
pub use layout::Layout;
pub use loader::load;
pub(crate) use stack::USER;
pub use stack::{Launch, StackError, fill_stack, map_stack};
