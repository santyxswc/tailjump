/*
 * @file limit.rs
 * @brief What a sample can take from the host, and the count of its pages.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What a sample can take from the host, and the count of its pages.

use alloc::sync::Arc;
use core::error::Error;
use core::fmt;
use core::sync::atomic::{AtomicUsize, Ordering};

/// @brief What an address space may take from the host.
///
/// There is no default: the values are a policy of the embedder. Zero is valid
/// and allows nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Limits {
    /// @brief Pages of content that can exist at once, in the address space and
    /// in all its snapshots together.
    pub pages: usize,
    /// @brief Size in bytes of the largest mapping that can be asked for.
    pub mapping_size: u64,
    /// @brief Number of mappings, counted after joining those that continue
    /// each other.
    pub mappings: usize,
    /// @brief Size in bytes of the largest object.
    pub object_size: u64,
    /// @brief Number of objects.
    pub objects: usize,
}

/// @brief The limit that an operation would have exceeded.
///
/// The operation has not been done, not even in part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Limit {
    /// @brief [`Limits::pages`].
    Pages,
    /// @brief [`Limits::mapping_size`].
    MappingSize,
    /// @brief [`Limits::mappings`].
    Mappings,
    /// @brief [`Limits::object_size`].
    ObjectSize,
    /// @brief [`Limits::objects`].
    Objects,
}

impl fmt::Display for Limit {
    /// @brief Writes a sentence that explains which limit it is.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Pages => "the memory budget is exhausted",
            Self::MappingSize => "the mapping is larger than allowed",
            Self::Mappings => "there would be more mappings than allowed",
            Self::ObjectSize => "the object would be larger than allowed",
            Self::Objects => "there would be more objects than allowed",
        })
    }
}

impl Error for Limit {}

/// @brief Counts the pages of an address space and of its snapshots.
///
/// The count is atomic because a snapshot can be sent to another thread.
#[derive(Debug)]
pub(super) struct Pool {
    /// @brief Highest count allowed.
    limit: usize,
    /// @brief Pages that exist or are reserved.
    used: AtomicUsize,
}

impl Pool {
    /// @brief Makes a pool without pages.
    ///
    /// @param limit Highest count allowed.
    ///
    /// @return The pool.
    pub fn new(limit: usize) -> Arc<Self> {
        let used = AtomicUsize::new(0);
        Arc::new(Self { limit, used })
    }

    /// @brief Gives the count.
    ///
    /// @return Pages that exist or are reserved.
    pub fn used(&self) -> usize {
        self.used.load(Ordering::Relaxed)
    }

    /// @brief Sets pages aside, so that taking them later cannot fail halfway.
    ///
    /// @param pages How many.
    ///
    /// @return The reservation. What is left of it goes back when it is dropped.
    ///
    /// @retval `Err(Limit::Pages)` There are not that many.
    pub fn reserve(self: &Arc<Self>, pages: usize) -> Result<Reservation, Limit> {
        self.used
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
                used.checked_add(pages).filter(|total| *total <= self.limit)
            })
            .map_err(|_| Limit::Pages)?;
        Ok(Reservation {
            pool: Arc::clone(self),
            pages,
        })
    }
}

/// @brief Pages set aside for one operation.
pub(super) struct Reservation {
    /// @brief Where they are counted.
    pool: Arc<Pool>,
    /// @brief Those that have not been taken.
    pages: usize,
}

impl Reservation {
    /// @brief Takes one page.
    ///
    /// @return The charge, to be kept with the page.
    ///
    /// @retval `Err(Limit::Pages)` All have been taken. It does not happen if
    /// the operation counted well what it needs.
    pub fn take(&mut self) -> Result<Charge, Limit> {
        self.pages = self.pages.checked_sub(1).ok_or(Limit::Pages)?;
        Ok(Charge(Arc::clone(&self.pool)))
    }
}

impl Drop for Reservation {
    /// @brief Gives back what was not taken.
    fn drop(&mut self) {
        self.pool.used.fetch_sub(self.pages, Ordering::Relaxed);
    }
}

/// @brief One page in the count, for as long as this value exists.
pub(super) struct Charge(Arc<Pool>);

impl Drop for Charge {
    /// @brief Takes the page out of the count.
    fn drop(&mut self) {
        self.0.used.fetch_sub(1, Ordering::Relaxed);
    }
}
