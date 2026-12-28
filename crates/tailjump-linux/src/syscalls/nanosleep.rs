/*
 * @file nanosleep.rs
 * @brief The system calls nanosleep and clock_nanosleep.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system calls nanosleep and clock_nanosleep.
//!
//! They do not wait. The virtual clock goes to the moment when the program
//! would wake up, so the program cannot tell.

use super::{Answer, Context, Failure, SystemCall, user};
use crate::clock::{Clock, SECOND};
use crate::errno::Errno;

/// @brief The entry of `nanosleep`.
pub const CALL: SystemCall = SystemCall {
    number: 35,
    support: "it returns at once, and the virtual clock moves",
    run: nanosleep,
};

/// @brief The entry of `clock_nanosleep`.
pub const CLOCK: SystemCall = SystemCall {
    number: 230,
    support: "as `nanosleep`; the clocks of the processor time are not here",
    run: clock_nanosleep,
};

/// @brief `nanosleep(rqtp, rmtp)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address of the time to sleep, and one for what is left,
/// which nothing writes because no signal wakes the program up.
///
/// @return Zero, or why it did not sleep.
fn nanosleep(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [request, ..] = *arguments;
    let time = duration(context, request)?;
    sleep(context, time);
    Ok(0)
}

/// @brief `clock_nanosleep(which_clock, flags, rqtp, rmtp)`.
///
/// @param context What a system call receives.
///
/// @param arguments The clock, whether the time is a moment, the address of the
/// time, and one for what is left.
///
/// @return Zero, or why it did not sleep.
fn clock_nanosleep(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [clock, flags, request, ..] = *arguments;
    let counter = context.cpu.time_stamp();
    let now = match clock & 0xffff_ffff {
        // CLOCK_REALTIME and CLOCK_TAI
        0 | 11 => Clock::date(counter),
        // CLOCK_MONOTONIC and CLOCK_BOOTTIME
        1 | 7 => counter,
        2..=6 => return Err(Errno::Eopnotsupp.into()),
        // The alarms need a privilege, and the others do not exist.
        8 | 9 => return Err(Errno::Eperm.into()),
        _ => return Err(Errno::Einval.into()),
    };
    let time = duration(context, request)?;
    // TIMER_ABSTIME
    let time = if flags & 1 == 0 {
        time
    } else {
        time.saturating_sub(now)
    };
    sleep(context, time);
    Ok(0)
}

/// @brief Reads a time.
///
/// @param context What a system call receives.
///
/// @param address Address of a `struct timespec`.
///
/// @return Nanoseconds.
///
/// @retval `Err(Failure)` It cannot be read, or is not valid.
fn duration(context: &Context<'_>, address: u64) -> Result<u64, Failure> {
    let [seconds, rest] = user::words(context.space, address)?;
    if seconds.cast_signed() < 0 || rest >= SECOND {
        return Err(Errno::Einval.into());
    }
    Ok(seconds.saturating_mul(SECOND).saturating_add(rest))
}

/// @brief Moves the clock.
///
/// @param context What a system call receives.
///
/// @param time Nanoseconds.
fn sleep(context: &mut Context<'_>, time: u64) {
    let counter = context.cpu.time_stamp();
    let end = context.process.clock.sleep(counter, time);
    context.cpu.set_time_stamp(end);
}
