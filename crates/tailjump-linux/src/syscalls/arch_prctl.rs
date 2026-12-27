/*
 * @file arch_prctl.rs
 * @brief The system call arch_prctl.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system call arch_prctl.

use tailjump_core::inst::Segment;

use super::{Answer, Context, SystemCall, user};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 158,
    support: "the bases of FS and GS",
    run,
};

/// @brief `arch_prctl(option, arg2)`.
///
/// @param context What a system call receives.
///
/// @param arguments The operation, and a base or the address for one.
///
/// @return Zero, or why it failed.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [option, value, ..] = *arguments;
    let (segment, set) = match option & 0xffff_ffff {
        // ARCH_SET_GS, ARCH_SET_FS, ARCH_GET_FS and ARCH_GET_GS
        0x1001 => (Segment::Gs, true),
        0x1002 => (Segment::Fs, true),
        0x1003 => (Segment::Fs, false),
        0x1004 => (Segment::Gs, false),
        _ => return Err(Errno::Einval.into()),
    };
    if set {
        // Which also refuses the addresses that are not canonical.
        if value >= context.process.addresses.layout.task_size() {
            return Err(Errno::Eperm.into());
        }
        context.cpu.set_segment_base(segment, value);
    } else {
        let base = context.cpu.segment_base(segment);
        user::store_words(context, value, [base])?;
    }
    Ok(0)
}
