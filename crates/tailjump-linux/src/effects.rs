/*
 * @file effects.rs
 * @brief What a system call does to the memory of the program.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What a system call does to the memory of the program.
//!
//! The hooks of the machine see what the instructions write. What the kernel
//! writes for the program, and how it changes the mappings, goes to an
//! [`Observer`] while [`dispatch_with`](crate::syscalls::dispatch_with) runs.
//! Nothing is stored here, so there is no limit after which something would
//! not be told.

use tailjump_core::mem::{Backing, ObjectId, PageRange, PageSpan, Permissions};

use crate::process::Call;

/// @brief A change to the memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Effect {
    /// @brief Bytes were written, in one page: those that `read` puts in a
    /// buffer, or those that `write` puts in a memfd.
    Write {
        /// @brief Address of the first byte, or `None` if they went to an
        /// object and not through a mapping.
        address: Option<u64>,
        /// @brief The page and the part of it.
        span: PageSpan,
    },
    /// @brief An object has another size. From the smaller of the two on, it has
    /// only zeros, and the pages that are past the new end do not exist.
    Resize {
        /// @brief The object.
        object: ObjectId,
        /// @brief The size that it had.
        old: u64,
        /// @brief The size that it has.
        new: u64,
    },
    /// @brief A range was mapped. What was there before is not mapped any more.
    Map {
        /// @brief Where.
        range: PageRange,
        /// @brief What the program can do there.
        permissions: Permissions,
        /// @brief Where the bytes come from.
        backing: Backing,
    },
    /// @brief Nothing is mapped in a range now. Maybe nothing was before.
    Unmap {
        /// @brief Where.
        range: PageRange,
    },
    /// @brief A range has these permissions now. It can have had them before.
    Protect {
        /// @brief Where.
        range: PageRange,
        /// @brief The permissions.
        permissions: Permissions,
    },
}

/// @brief Whoever wants to know what the system calls do to the memory.
pub trait Observer {
    /// @brief Receives a change, after it was made.
    ///
    /// A call can make several, and one that then fails or ends the program has
    /// told those that it made.
    ///
    /// @param call The system call that made it.
    ///
    /// @param effect The change.
    fn observe(&mut self, call: &Call, effect: &Effect);
}

/// @brief Nobody observes.
impl Observer for () {
    /// @brief Does nothing.
    ///
    /// @param _call The system call.
    ///
    /// @param _effect The change.
    fn observe(&mut self, _call: &Call, _effect: &Effect) {}
}

/// @brief Tells the observer what one system call does.
pub struct Effects<'a> {
    /// @brief The call.
    pub(crate) call: Call,
    /// @brief Who receives it.
    pub(crate) observer: &'a mut dyn Observer,
}

impl Effects<'_> {
    /// @brief Tells a change.
    ///
    /// @param effect The change.
    pub(crate) fn tell(&mut self, effect: Effect) {
        self.observer.observe(&self.call, &effect);
    }
}
