/*
 * @file mem.rs
 * @brief The memory of an emulated program.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief The memory of an emulated program: objects, and mappings that point
//! at them.
//!
//! An [`AddressSpace`] has two tables. The first one has the **objects**: files
//! and shared memory, each with a size and its own pages. The second one has the
//! **mappings**: ranges of addresses with permissions and a [`Backing`], which
//! is an object or nothing. A private mapping copies a page the first time it
//! writes to it, and a shared one writes to the object.
//!
//! ```
//! use tailjump_core::mem::{
//!     AddressSpace, Backing, Bounds, Limits, Overlap, PageRange, Paging, Permissions,
//! };
//!
//! let usable = PageRange::new(0x1_0000, 0x7fff_fffe_f000)?;
//! let limits = Limits {
//!     pages: 1024,
//!     mapping_size: 1 << 40,
//!     mappings: 100,
//!     object_size: 1 << 20,
//!     objects: 100,
//! };
//! let mut space = AddressSpace::new(Bounds::new(Paging::FourLevel, usable)?, limits);
//!
//! // Code is written through one mapping of an object...
//! let object = space.create_object(&[])?;
//! space.resize_object(object, 0x1000)?;
//! let writable = PageRange::new(0x20_0000, 0x1000)?;
//! let backing = Backing::Shared { object, offset: 0 };
//! let write = Permissions::READ | Permissions::WRITE;
//! space.map(writable, write, backing, Overlap::Refuse)?;
//! space.write(0x20_0000, &[0xc3])?;
//! let written = space.page_at(0x20_0000)?;
//! space.unmap(writable)?;
//!
//! // ...and executed through another one. It is the same page.
//! let executable = PageRange::new(0x40_0000, 0x1000)?;
//! let execute = Permissions::READ | Permissions::EXECUTE;
//! space.map(executable, execute, backing, Overlap::Refuse)?;
//! let mut code = [0];
//! space.fetch(0x40_0000, &mut code)?;
//! assert_eq!(code, [0xc3]);
//! assert_eq!(space.page_at(0x40_0000)?, written);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # Failures
//!
//! Every operation either is done completely or changes nothing. This includes
//! a write that crosses into a page where it is not allowed: an instruction
//! never happens by halves. A kernel does copy a part in that case, and
//! [`AddressSpace::accessible_prefix`] tells how much.
//!
//! What the sample did wrong is a [`Fault`]. What the host does not grant is a
//! [`Limit`].
//!
//! # Snapshots
//!
//! Cloning an [`AddressSpace`] is a snapshot of everything in it, the objects
//! included. The clone shares the memory of the pages, and each side copies a
//! page when it writes to it. A clone is independent in all but one thing: the
//! budget of pages is for all the clones together, because what it protects is
//! the memory of the host. A write that has to separate a page from a snapshot
//! can exhaust it.
//!
//! # Limits
//!
//! [`Limits::pages`] counts the pages of content that exist. The tables are not
//! counted. Their size is proportional to the pages, mappings and objects, all
//! of them limited, and each snapshot has its own.
//!
//! # Cost
//!
//! With *m* mappings, *o* objects and *p* pages written, an access takes
//! O(log m + log o + log p) for each page it touches, and it does each search
//! more than once, because it checks everything before it changes anything. An
//! instruction that finds its bytes in one of the pages that were just used
//! searches for nothing. An access allocates nothing, except the page when a
//! write has to make one. A change of
//! the mappings takes time in proportion to the mappings and the written pages
//! of its range. A clone, a search for a free range and a change of the size of
//! an object can visit every mapping.

mod access;
mod bounds;
mod fault;
mod limit;
mod mapping;
mod object;
mod page;
mod range;
mod recent;
mod space;

pub use bounds::{Bounds, BoundsError, Paging};
pub use fault::{Access, Fault, FaultKind, WriteError};
pub use limit::{Limit, Limits};
pub use mapping::{Backing, MapError, Mapping, Overlap, Permissions, ProtectError, Search};
pub use object::{ObjectError, ObjectId};
pub use page::{PageId, PageSpan, PageVersion};
pub use range::{PAGE_SIZE, PageRange, RangeError};
pub use space::AddressSpace;
