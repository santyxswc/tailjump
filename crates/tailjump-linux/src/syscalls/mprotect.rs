/*
 * @file mprotect.rs
 * @brief The system call mprotect.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The system call mprotect.

use tailjump_core::mem::{
    Access, AddressSpace, Backing, PAGE_SIZE, PageRange, Permissions, ProtectError,
};

use super::mmap::{TOTAL_MEMORY, permissions};
use super::{Answer, Context, Failure, SystemCall};
use crate::effects::Effect;
use crate::errno::Errno;
use crate::files::Files;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 10,
    support: "complete, except PROT_GROWSDOWN and PROT_GROWSUP",
    run,
};

/// @brief `PROT_READ`, `PROT_WRITE`, `PROT_EXEC` and `PROT_SEM`.
const PROTECTIONS: u64 = 0xf;

/// @brief `mprotect(start, len, prot)`.
///
/// As in Linux, if it fails because of a part of the range, what is before that
/// part has changed.
///
/// @param context What a system call receives.
///
/// @param arguments The address, the size and the protection.
///
/// @return Zero, or why it failed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, size, protection, ..] = *arguments;
    if address % PAGE_SIZE != 0 {
        return Err(Errno::Einval.into());
    }
    if size == 0 {
        return Ok(0);
    }
    let size = size.checked_next_multiple_of(PAGE_SIZE);
    let size = size.ok_or(Errno::Enomem)?;
    let range = PageRange::new(address, size).map_err(|_| Errno::Enomem)?;
    if protection & !PROTECTIONS != 0 {
        return Err(Errno::Einval.into());
    }
    let access = permissions(protection);
    let refused = refusal(context.space, &context.process.files, range, access);
    let end = refused.map_or(range.end(), |(address, _)| address);
    protect(context, range.start(), end, access)?;
    match refused {
        Some((_, error)) => Err(error.into()),
        None => Ok(0),
    }
}

/// @brief Finds the first part of a range that cannot have some permissions.
///
/// @param space The memory.
///
/// @param files The files of the process, which it cannot write.
///
/// @param range The range.
///
/// @param access The permissions.
///
/// @return Its address and the error, or `None` if all of it can.
fn refusal(
    space: &AddressSpace,
    files: &Files,
    range: PageRange,
    access: Permissions,
) -> Option<(u64, Errno)> {
    let writes = access.allow(Access::Write);
    let mut next = range.start();
    while next < range.end() {
        let Some(mapping) = space.mapping_at(next) else {
            return Some((next, Errno::Enomem));
        };
        let end = mapping.range.end().min(range.end());
        match mapping.backing {
            Backing::Shared { object, .. } if writes && files.has(object) => {
                return Some((next, Errno::Eacces));
            }
            Backing::Anonymous | Backing::Private { .. }
                if writes
                    && !mapping.permissions.allow(Access::Write)
                    && end.saturating_sub(next) > TOTAL_MEMORY =>
            {
                return Some((next, Errno::Enomem));
            }
            _ => next = end,
        }
    }
    None
}

/// @brief Changes the permissions of what is between two addresses.
///
/// @param context What a system call receives.
///
/// @param start The first address.
///
/// @param end The first address after it. All that is between them is mapped.
///
/// @param permissions The permissions.
///
/// @return Nothing.
///
/// @retval `Err(Failure)` The emulator does not grant so many mappings.
fn protect(
    context: &mut Context<'_>,
    start: u64,
    end: u64,
    permissions: Permissions,
) -> Result<(), Failure> {
    let Ok(range) = PageRange::new(start, end.saturating_sub(start)) else {
        // There is nothing before the part that failed.
        return Ok(());
    };
    context
        .space
        .protect(range, permissions)
        .map_err(|error| match error {
            ProtectError::Limit(limit) => Failure::from(limit),
            // It was checked that all of it is mapped.
            _ => Errno::Enomem.into(),
        })?;
    context.effects.tell(Effect::Protect { range, permissions });
    Ok(())
}
