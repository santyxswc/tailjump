/*
 * @file mremap.rs
 * @brief The system call mremap.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call mremap.

use tailjump_core::mem::{
    Access, Backing, MapError, Mapping, Overlap, PAGE_SIZE, PageRange, Permissions, ProtectError,
};

use super::mmap::{TOTAL_MEMORY, find_place};
use super::{Answer, Context, Failure, SystemCall, unknown, user};
use crate::effects::Effect;
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 25,
    support: "a mapping becomes smaller or larger, and moves with MREMAP_MAYMOVE; with the other flags it is as a call that is not here",
    run,
};

/// @brief `MREMAP_MAYMOVE`.
const MAY_MOVE: u64 = 1;

/// @brief `mremap(addr, old_len, new_len, flags, new_addr)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address, the size that it has, the one that it will
/// have, the flags, and an address that only other flags use.
///
/// @return The address, or why nothing changed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, old, new, flags, ..] = *arguments;
    if flags & !0b111 != 0 {
        return Err(Errno::Einval.into());
    }
    if flags & !MAY_MOVE != 0 {
        // Both of the other flags need it.
        if flags & MAY_MOVE == 0 {
            return Err(Errno::Einval.into());
        }
        return unknown(context, context.effects.call);
    }
    let old = old.checked_next_multiple_of(PAGE_SIZE).unwrap_or_default();
    let new = new.checked_next_multiple_of(PAGE_SIZE).unwrap_or_default();
    if address % PAGE_SIZE != 0 || new == 0 {
        return Err(Errno::Einval.into());
    }
    let mapping = context.space.mapping_at(address).ok_or(Errno::Efault)?;
    let mapping = *mapping;
    if old == 0 {
        // It would be a second mapping of shared memory.
        return match mapping.backing {
            Backing::Shared { .. } => unknown(context, context.effects.call),
            _ => Err(Errno::Einval.into()),
        };
    }
    let range = PageRange::new(address, old).map_err(|_| Errno::Einval)?;
    if let Some(size) = old.checked_sub(new) {
        if let Ok(tail) = PageRange::new(address.saturating_add(new), size) {
            context.space.unmap(tail)?;
            context.effects.tell(Effect::Unmap { range: tail });
        }
        return Ok(address);
    }
    let rest = mapping.range.end().saturating_sub(address);
    if old > rest {
        return Err(Errno::Efault.into());
    }
    let more = new.saturating_sub(old);
    if more > TOTAL_MEMORY && mapping.permissions.allow(Access::Write) {
        return Err(Errno::Enomem.into());
    }
    let backing = later(
        mapping.backing,
        address.saturating_sub(mapping.range.start()),
    );
    if old == rest && extend(context, range, more, mapping.permissions, backing)? {
        return Ok(address);
    }
    if flags & MAY_MOVE == 0 {
        return Err(Errno::Enomem.into());
    }
    let layout = context.process.addresses.layout;
    let to = find_place(context.space, &layout, new, address, backing)?;
    relocate(context, range, to, &Mapping { backing, ..mapping })?;
    Ok(to.start())
}

/// @brief Gives what is behind a later part of a mapping.
///
/// @param backing What is behind the start.
///
/// @param distance How far the part is.
///
/// @return What is behind it.
const fn later(backing: Backing, distance: u64) -> Backing {
    match backing {
        Backing::Anonymous => Backing::Anonymous,
        Backing::Private { object, offset } => Backing::Private {
            object,
            offset: offset.saturating_add(distance),
        },
        Backing::Shared { object, offset } => Backing::Shared {
            object,
            offset: offset.saturating_add(distance),
        },
    }
}

/// @brief Makes a mapping larger where it is.
///
/// @param context What a system call receives.
///
/// @param range The part that the program gave, up to the end of the mapping.
///
/// @param more How much to add.
///
/// @param permissions Its permissions.
///
/// @param backing What is behind the part.
///
/// @return Whether it was done. It is not if there is something in the way.
///
/// @retval `Err(Failure)` The emulator does not grant it.
fn extend(
    context: &mut Context<'_>,
    range: PageRange,
    more: u64,
    permissions: Permissions,
    backing: Backing,
) -> Result<bool, Failure> {
    let Ok(rest) = PageRange::new(range.end(), more) else {
        return Ok(false);
    };
    let backing = later(backing, range.size());
    let space = &mut *context.space;
    match space.map(rest, permissions, backing, Overlap::Refuse) {
        Ok(()) => {
            context.effects.tell(Effect::Map {
                range: rest,
                permissions,
                backing,
            });
            Ok(true)
        }
        Err(MapError::Limit(limit)) => Err(limit.into()),
        Err(MapError::OffsetOverflow) => Err(Errno::Einval.into()),
        Err(_) => Ok(false),
    }
}

/// @brief Moves a part of a mapping, a page at a time, so that no page takes
/// memory twice.
///
/// @param context What a system call receives.
///
/// @param from The part.
///
/// @param to Where it goes, which is larger.
///
/// @param mapping Its permissions, and what is behind the part.
///
/// @return Nothing.
///
/// @retval `Err(Failure)` The emulator does not grant it.
fn relocate(
    context: &mut Context<'_>,
    from: PageRange,
    to: PageRange,
    mapping: &Mapping,
) -> Result<(), Failure> {
    let backing = mapping.backing;
    let copies = !matches!(backing, Backing::Shared { .. });
    let permissions = if copies {
        Permissions::READ.union(Permissions::WRITE)
    } else {
        mapping.permissions
    };
    let map = |error| match error {
        MapError::Limit(limit) => Failure::from(limit),
        _ => Errno::Enomem.into(),
    };
    let space = &mut *context.space;
    space
        .map(to, permissions, backing, Overlap::Refuse)
        .map_err(map)?;
    context.effects.tell(Effect::Map {
        range: to,
        permissions,
        backing,
    });
    let mut rest = Some(from);
    while copies
        && let Some(left) = rest
        && let Some(page) = space.first_stored(left)
    {
        let mut bytes = [0; 4096];
        // What is past the end of a file does not exist in the new place
        // either.
        if space.peek(page, &mut bytes).is_ok() {
            let target = page.saturating_sub(from.start());
            let target = to.start().saturating_add(target);
            user::store(space, &mut context.effects, target, &bytes)?;
        }
        let next = page.saturating_add(PAGE_SIZE);
        if let Ok(done) = PageRange::new(left.start(), next.saturating_sub(left.start())) {
            space.unmap(done)?;
            context.effects.tell(Effect::Unmap { range: done });
        }
        rest = PageRange::new(next, left.end().saturating_sub(next)).ok();
    }
    if let Some(range) = rest {
        space.unmap(range)?;
        context.effects.tell(Effect::Unmap { range });
    }
    if copies {
        let permissions = mapping.permissions;
        // All of it was just mapped, so the only error is a limit.
        if let Err(ProtectError::Limit(limit)) = space.protect(to, permissions) {
            return Err(limit.into());
        }
        let range = to;
        context.effects.tell(Effect::Protect { range, permissions });
    }
    Ok(())
}
