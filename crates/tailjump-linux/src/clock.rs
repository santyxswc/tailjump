/*
 * @file clock.rs
 * @brief The virtual clock.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief The virtual clock.
//!
//! The only source of time is the time-stamp counter of the processor, which
//! goes up by one with each instruction. It counts nanoseconds from the start
//! of the machine that the program sees, so a run gives the same times
//! whatever the host is and however long it takes.

/// @brief Nanoseconds in a second.
pub(crate) const SECOND: u64 = 1_000_000_000;

/// @brief The time-stamp counter when a program starts: the machine has been on
/// for three hours. A program that looks for a machine that has just started
/// does not find one.
pub const START: u64 = 3 * 3600 * SECOND;

/// @brief The date when the machine started, in seconds of the Unix epoch:
/// 2026-01-01 00:00:00 UTC.
pub const BOOT_DATE: u64 = 1_767_225_600;

/// @brief The latest time, in nanoseconds: what the kernel can count. A program
/// that sleeps for longer wakes up here.
const LAST: u64 = i64::MAX.cast_unsigned();

/// @brief What a process needs to know its times, besides the counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Clock {
    /// @brief The counter when it started.
    pub started: u64,
    /// @brief How long it has slept.
    pub slept: u64,
}

impl Clock {
    /// @brief Gives the date.
    ///
    /// @param counter The time-stamp counter.
    ///
    /// @return Nanoseconds since 1970.
    pub const fn date(counter: u64) -> u64 {
        BOOT_DATE.saturating_mul(SECOND).saturating_add(counter)
    }

    /// @brief Gives the time that the process has used the processor.
    ///
    /// @param counter The time-stamp counter.
    ///
    /// @return Nanoseconds.
    pub const fn used(&self, counter: u64) -> u64 {
        counter
            .saturating_sub(self.started)
            .saturating_sub(self.slept)
    }

    /// @brief Lets time go by without executing anything.
    ///
    /// @param counter The time-stamp counter.
    ///
    /// @param time Nanoseconds.
    ///
    /// @return The new value of the counter.
    pub fn sleep(&mut self, counter: u64, time: u64) -> u64 {
        let end = counter.saturating_add(time).min(LAST).max(counter);
        self.slept = self.slept.saturating_add(end.saturating_sub(counter));
        end
    }
}
