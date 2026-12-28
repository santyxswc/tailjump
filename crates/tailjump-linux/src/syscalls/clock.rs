/*
 * @file clock.rs
 * @brief The system calls that read a clock.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The system calls that read a clock.
//!
//! All of them read the virtual clock.

use super::{Answer, Context, SystemCall, user};
use crate::clock::{Clock, SECOND};
use crate::errno::Errno;

/// @brief The entry of `gettimeofday`.
pub const DAY: SystemCall = SystemCall {
    number: 96,
    support: "the virtual clock; the time zone is UTC",
    run: gettimeofday,
};

/// @brief The entry of `time`.
pub const TIME: SystemCall = SystemCall {
    number: 201,
    support: "the virtual clock",
    run: time,
};

/// @brief The entry of `clock_gettime`.
pub const CLOCK: SystemCall = SystemCall {
    number: 228,
    support: "the virtual clock, for every clock of Linux but those of a device or another process",
    run: clock_gettime,
};

/// @brief How often the coarse clocks change: 250 times in a second.
const TICK: u64 = SECOND / 250;

/// @brief `gettimeofday(tv, tz)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address for the time and the one for the time zone.
///
/// @return Zero, or that one of them cannot be written.
fn gettimeofday(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [time, zone, ..] = *arguments;
    let now = Clock::date(context.cpu.time_stamp());
    if time != 0 {
        let words = [now.div_euclid(SECOND), now.rem_euclid(SECOND) / 1000];
        user::store_words(context, time, words)?;
    }
    if zone != 0 {
        user::store_words(context, zone, [0])?;
    }
    Ok(0)
}

/// @brief `time(tloc)`.
///
/// @param context What a system call receives.
///
/// @param arguments The address for the time, or zero.
///
/// @return The seconds since 1970, or that they cannot be written.
fn time(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [address, ..] = *arguments;
    let now = Clock::date(context.cpu.time_stamp()).div_euclid(SECOND);
    if address != 0 {
        user::store_words(context, address, [now])?;
    }
    Ok(now)
}

/// @brief `clock_gettime(which_clock, tp)`.
///
/// @param context What a system call receives.
///
/// @param arguments The clock and the address for the time.
///
/// @return Zero, or why there is no time.
fn clock_gettime(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [clock, address, ..] = *arguments;
    let counter = context.cpu.time_stamp();
    let coarse = |time: u64| time.saturating_sub(time.rem_euclid(TICK));
    let now = match clock & 0xffff_ffff {
        // CLOCK_REALTIME, CLOCK_REALTIME_ALARM and CLOCK_TAI
        0 | 8 | 11 => Clock::date(counter),
        // CLOCK_MONOTONIC, CLOCK_MONOTONIC_RAW, CLOCK_BOOTTIME and
        // CLOCK_BOOTTIME_ALARM
        1 | 4 | 7 | 9 => counter,
        // CLOCK_PROCESS_CPUTIME_ID and CLOCK_THREAD_CPUTIME_ID
        2 | 3 => context.process.clock.used(counter),
        // CLOCK_REALTIME_COARSE and CLOCK_MONOTONIC_COARSE
        5 => coarse(Clock::date(counter)),
        6 => coarse(counter),
        _ => return Err(Errno::Einval.into()),
    };
    let words = [now.div_euclid(SECOND), now.rem_euclid(SECOND)];
    user::store_words(context, address, words)?;
    Ok(0)
}
