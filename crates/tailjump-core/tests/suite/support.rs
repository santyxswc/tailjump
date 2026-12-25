/*
 * @file support.rs
 * @brief Shortcuts shared by the tests.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Shortcuts shared by the tests.

use tailjump_core::mem::{
    Access, AddressSpace, Backing, Bounds, Fault, FaultKind, Limits, ObjectId, Overlap, PageRange,
    Paging, Permissions, WriteError,
};

/// @brief Size of a page.
pub const PAGE: u64 = 4096;

/// @brief Lowest usable address of the tests.
pub const LOWEST: u64 = 0x1_0000;

/// @brief First address after the usable ones.
pub const END: u64 = 0x7fff_ffff_f000;

/// @brief First address that is not canonical.
pub const HOLE: u64 = 1 << 47;

/// @brief An address in the middle of nowhere.
pub const BASE: u64 = 0x40_0000;

/// @brief Read and write.
pub const RW: Permissions = Permissions::READ.union(Permissions::WRITE);

/// @brief Read only.
pub const R: Permissions = Permissions::READ;

/// @brief Limits that a test does not reach unless it wants to.
pub const LIMITS: Limits = Limits {
    pages: 256,
    mapping_size: 1 << 41,
    mappings: 64,
    object_size: 1 << 20,
    objects: 16,
};

/// @brief An empty address space.
///
/// @param limits The limits.
///
/// @return The address space.
pub fn space_with(limits: Limits) -> AddressSpace {
    let usable = PageRange::new(LOWEST, END - LOWEST).expect("a valid range");
    let bounds = Bounds::new(Paging::FourLevel, usable).expect("valid bounds");
    AddressSpace::new(bounds, limits)
}

/// @brief An empty address space with [`LIMITS`].
///
/// @return The address space.
pub fn space() -> AddressSpace {
    space_with(LIMITS)
}

/// @brief A range of whole pages.
///
/// @param start Address of the first page.
///
/// @param count Number of pages.
///
/// @return The range.
pub fn pages(start: u64, count: u64) -> PageRange {
    PageRange::new(start, count * PAGE).expect("a valid range")
}

/// @brief Maps anonymous memory where nothing is mapped.
///
/// @param space The address space.
///
/// @param start Address of the first page.
///
/// @param count Number of pages.
///
/// @param permissions The permissions.
pub fn map_anonymous(space: &mut AddressSpace, start: u64, count: u64, permissions: Permissions) {
    space
        .map(
            pages(start, count),
            permissions,
            Backing::Anonymous,
            Overlap::Refuse,
        )
        .expect("the range is free");
}

/// @brief A private mapping of an object.
///
/// @param object The object.
///
/// @param page First page of the object.
///
/// @return The backing.
pub fn private(object: ObjectId, page: u64) -> Backing {
    Backing::Private {
        object,
        offset: page * PAGE,
    }
}

/// @brief A shared mapping of an object.
///
/// @param object The object.
///
/// @param page First page of the object.
///
/// @return The backing.
pub fn shared(object: ObjectId, page: u64) -> Backing {
    Backing::Shared {
        object,
        offset: page * PAGE,
    }
}

/// @brief Reads bytes whatever the permissions.
///
/// @param space The address space.
///
/// @param address Address of the first byte.
///
/// @return The bytes.
pub fn peek<const N: usize>(space: &AddressSpace, address: u64) -> [u8; N] {
    let mut bytes = [0xee; N];
    space.peek(address, &mut bytes).expect("it is mapped");
    bytes
}

/// @brief A fault for lack of a mapping.
///
/// @param address Its address.
///
/// @return The fault.
pub fn unmapped(address: u64) -> Fault {
    let kind = FaultKind::Unmapped;
    Fault { address, kind }
}

/// @brief A fault for lack of a permission.
///
/// @param address Its address.
///
/// @param access The access.
///
/// @return The fault.
pub fn denied(address: u64, access: Access) -> Fault {
    let kind = FaultKind::Protection { access };
    Fault { address, kind }
}

/// @brief A fault past the end of an object.
///
/// @param address Its address.
///
/// @return The fault.
pub fn beyond(address: u64) -> Fault {
    let kind = FaultKind::BeyondObject;
    Fault { address, kind }
}

/// @brief A fault for an address that is not canonical.
///
/// @param address Its address.
///
/// @return The fault.
pub fn non_canonical(address: u64) -> Fault {
    let kind = FaultKind::NonCanonical;
    Fault { address, kind }
}

/// @brief The error of a write that faults.
///
/// @param fault The fault.
///
/// @return The error.
///
/// @retval `Err(WriteError::Fault)` Always.
pub fn refused(fault: Fault) -> Result<(), WriteError> {
    Err(WriteError::Fault(fault))
}

/// @brief Start, number of pages and permissions of every mapping.
///
/// @param space The address space.
///
/// @return One entry for each mapping.
pub fn layout(space: &AddressSpace) -> Vec<(u64, u64, String)> {
    space
        .mappings()
        .map(|mapping| {
            let range = mapping.range;
            let count = range.size() / PAGE;
            (range.start(), count, mapping.permissions.to_string())
        })
        .collect()
}
