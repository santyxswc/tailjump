/*
 * @file mapping.rs
 * @brief What is mapped, with which permissions and from where.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief What is mapped, with which permissions and from where.

use core::error::Error;
use core::fmt;
use core::ops::BitOr;

use super::fault::Access;
use super::limit::Limit;
use super::object::ObjectId;
use super::range::{PAGE_SIZE, PageRange};

/// @brief What a program can do with the bytes of a mapping.
///
/// The three permissions are independent, and an access needs exactly its own.
/// The page tables of x86-64 cannot express a page that is written or executed
/// and not read. Whoever wants that behaviour adds [`Permissions::READ`].
///
/// ```
/// use tailjump_core::mem::{Access, Permissions};
///
/// let code = Permissions::READ | Permissions::EXECUTE;
/// assert!(code.allow(Access::Execute) && !code.allow(Access::Write));
/// assert_eq!(code.to_string(), "r-x");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Permissions(u8);

impl Permissions {
    /// @brief No access at all.
    pub const NONE: Self = Self(0);
    /// @brief The bytes can be read as data.
    pub const READ: Self = Self(1);
    /// @brief The bytes can be written.
    pub const WRITE: Self = Self(2);
    /// @brief The bytes can be executed.
    pub const EXECUTE: Self = Self(4);

    /// @brief Joins two sets of permissions. It is `|` for constants.
    ///
    /// @param other The other set.
    ///
    /// @return The permissions set in either.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// @brief Takes some permissions away.
    ///
    /// @param other The permissions.
    ///
    /// @return Those of this value that are not in the other.
    #[must_use]
    pub(super) const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// @brief Gives the permission that an access needs.
    ///
    /// @param access The access.
    ///
    /// @return The permission.
    #[must_use]
    pub(super) const fn of(access: Access) -> Self {
        match access {
            Access::Read => Self::READ,
            Access::Write => Self::WRITE,
            Access::Execute => Self::EXECUTE,
        }
    }

    /// @brief Tells whether all of some permissions are here.
    ///
    /// @param needed The permissions.
    ///
    /// @return `true` if they are.
    #[must_use]
    pub(super) const fn contain(self, needed: Self) -> bool {
        self.0 & needed.0 == needed.0
    }

    /// @brief Tells whether an access is allowed.
    ///
    /// @param access The access.
    ///
    /// @return `true` if the permission for it is set.
    #[must_use]
    pub const fn allow(self, access: Access) -> bool {
        self.contain(Self::of(access))
    }
}

impl BitOr for Permissions {
    type Output = Self;

    /// @brief Joins two sets of permissions.
    ///
    /// @param other The other set.
    ///
    /// @return The permissions set in either.
    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

impl fmt::Display for Permissions {
    /// @brief Writes the permissions as `rwx`, with `-` for the missing ones.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (access, name) in [
            (Access::Read, "r"),
            (Access::Write, "w"),
            (Access::Execute, "x"),
        ] {
            f.write_str(if self.allow(access) { name } else { "-" })?;
        }
        Ok(())
    }
}

/// @brief Where the bytes of a mapping come from, and where writes go.
///
/// There is no shared anonymous memory here. It is an object that nobody holds:
/// create one, map it as shared and release it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backing {
    /// @brief Zeros. Writes stay in the mapping.
    Anonymous,
    /// @brief An object. A page follows the content of the object until it is
    /// written through the mapping, and is a separate copy from then on.
    Private {
        /// @brief The object.
        object: ObjectId,
        /// @brief Offset of the first byte, a multiple of the page size.
        offset: u64,
    },
    /// @brief An object. Writes go to the object, and every other mapping that
    /// has not copied the page sees them.
    Shared {
        /// @brief The object.
        object: ObjectId,
        /// @brief Offset of the first byte, a multiple of the page size.
        offset: u64,
    },
}

impl Backing {
    /// @brief Gives the object and the offset.
    ///
    /// @return `None` for anonymous memory.
    #[must_use]
    pub const fn object(&self) -> Option<(ObjectId, u64)> {
        match *self {
            Self::Anonymous => None,
            Self::Private { object, offset } | Self::Shared { object, offset } => {
                Some((object, offset))
            }
        }
    }

    /// @brief Gives the backing of an address further on in the same mapping.
    ///
    /// @param distance Distance from the start, a multiple of the page size.
    ///
    /// @return The same backing with the offset moved.
    pub(super) const fn advanced(self, distance: u64) -> Self {
        match self {
            Self::Anonymous => Self::Anonymous,
            Self::Private { object, offset } => Self::Private {
                object,
                offset: offset.saturating_add(distance),
            },
            Self::Shared { object, offset } => Self::Shared {
                object,
                offset: offset.saturating_add(distance),
            },
        }
    }
}

/// @brief What to do when something is mapped where a mapping has to go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Overlap {
    /// @brief Fail and leave it there.
    Refuse,
    /// @brief Unmap it, as `MAP_FIXED` does on Linux.
    Replace,
}

/// @brief Where to look first for a free range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Search {
    /// @brief The highest range that fits, at the top of its gap.
    TopDown,
    /// @brief The lowest range that fits, at the bottom of its gap.
    BottomUp,
}

/// @brief A range of addresses with the same permissions and a continuous
/// backing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mapping {
    /// @brief The addresses.
    pub range: PageRange,
    /// @brief What a program can do there.
    pub permissions: Permissions,
    /// @brief Where the bytes come from.
    pub backing: Backing,
}

impl Mapping {
    /// @brief Gives the part of the mapping inside a range.
    ///
    /// @param start First address of the range.
    ///
    /// @param end First address after it.
    ///
    /// @return `None` if there is no such part.
    pub(super) fn part(&self, start: u64, end: u64) -> Option<Self> {
        let range = PageRange::between(self.range.start().max(start), self.range.end().min(end))?;
        let distance = range.start().saturating_sub(self.range.start());
        Some(Self {
            range,
            permissions: self.permissions,
            backing: self.backing.advanced(distance),
        })
    }

    /// @brief Joins this mapping with the next one if they are one in all but
    /// name.
    ///
    /// @param next A mapping above this one.
    ///
    /// @return `None` if there is a gap or a difference between them.
    pub(super) fn joined(&self, next: &Self) -> Option<Self> {
        let continues = self.range.end() == next.range.start()
            && self.permissions == next.permissions
            && self.backing.advanced(self.range.size()) == next.backing;
        let range = PageRange::between(self.range.start(), next.range.end())?;
        continues.then_some(Self { range, ..*self })
    }

    /// @brief Finds where the object behind the mapping ends.
    ///
    /// @param pages Number of pages of the object.
    ///
    /// @return The first address of the mapping without a page behind it, or
    /// the end of the mapping.
    pub(super) fn object_end(&self, pages: u64) -> u64 {
        let offset = self.backing.object().map_or(0, |(_, offset)| offset);
        let available = pages.saturating_mul(PAGE_SIZE).saturating_sub(offset);
        self.range
            .start()
            .saturating_add(available)
            .min(self.range.end())
    }
}

/// @brief Why something was not mapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum MapError {
    /// @brief The range is not inside [`Bounds::usable`](super::Bounds::usable).
    OutOfBounds,
    /// @brief The offset is not a multiple of the page size.
    UnalignedOffset,
    /// @brief The mapping would end at an offset that does not fit in 64 bits.
    OffsetOverflow,
    /// @brief There is no such object, or not any more.
    UnknownObject(ObjectId),
    /// @brief Something is mapped there, and [`Overlap::Refuse`] was asked for.
    Occupied {
        /// @brief First address of the range that is in use.
        address: u64,
    },
    /// @brief A limit would be exceeded.
    Limit(Limit),
}

impl fmt::Display for MapError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OutOfBounds => f.write_str("the range is outside the usable addresses"),
            Self::UnalignedOffset => f.write_str("the offset is not a multiple of the page size"),
            Self::OffsetOverflow => f.write_str("the mapping ends past the largest offset"),
            Self::UnknownObject(object) => write!(f, "there is no object {object}"),
            Self::Occupied { address } => write!(f, "something is mapped at {address:#x}"),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for MapError {}

impl From<Limit> for MapError {
    /// @brief Wraps a limit.
    ///
    /// @param limit The limit.
    ///
    /// @return The error.
    fn from(limit: Limit) -> Self {
        Self::Limit(limit)
    }
}

/// @brief Why the permissions of a range were not changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ProtectError {
    /// @brief The range is not mapped from end to end.
    Unmapped {
        /// @brief First address of the range where nothing is mapped.
        address: u64,
    },
    /// @brief A limit would be exceeded.
    Limit(Limit),
}

impl fmt::Display for ProtectError {
    /// @brief Writes a sentence that explains the error.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unmapped { address } => write!(f, "nothing is mapped at {address:#x}"),
            Self::Limit(limit) => limit.fmt(f),
        }
    }
}

impl Error for ProtectError {}

impl From<Limit> for ProtectError {
    /// @brief Wraps a limit.
    ///
    /// @param limit The limit.
    ///
    /// @return The error.
    fn from(limit: Limit) -> Self {
        Self::Limit(limit)
    }
}
