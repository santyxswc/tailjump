/*
 * @file measure.rs
 * @brief Measures the time that a program takes, and summarizes several times.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Measures the time that a program takes, and summarizes several times.

use std::fs;

use serde::{Deserialize, Serialize};
use tailjump::{Outcome, RunOptions, UnpackOptions, run, unpack};

/// @brief What is measured with each program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// @brief `tailjump run`: it is executed.
    Run,
    /// @brief `tailjump unpack`: it is executed, and each byte is followed.
    Unpack,
}

impl Way {
    /// @brief All of them.
    pub const ALL: [Self; 2] = [Self::Run, Self::Unpack];

    /// @brief Its name in the tables.
    ///
    /// @return One word.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::Unpack => "unpack",
        }
    }

    /// @brief Executes a program to its end.
    ///
    /// @param file The ELF file.
    ///
    /// @return How many instructions it executed.
    ///
    /// @retval `Err(_)` It did not end by itself, so the time says nothing.
    pub fn execute(self, file: &[u8]) -> Result<u64, String> {
        let options = RunOptions::default();
        let (outcome, instructions) = match self {
            Self::Run => {
                let done = run(file, &options).map_err(|error| error.to_string())?;
                (done.outcome, done.instructions)
            }
            Self::Unpack => {
                let options = UnpackOptions {
                    run: options,
                    ..UnpackOptions::default()
                };
                let done = unpack(file, &options).map_err(|error| error.to_string())?;
                (done.outcome, done.instructions)
            }
        };
        match (outcome, instructions) {
            (Outcome::Exited { .. }, Some(instructions)) => Ok(instructions),
            (outcome, _) => Err(format!("it ended in another way: {outcome:?}")),
        }
    }
}

/// @brief Reads how long this thread has been on a processor.
///
/// The time that it waited for one is not in it, so other work on the machine
/// disturbs less. It still shares the caches and the frequency with that work.
///
/// @return Nanoseconds.
///
/// @retval `Err(_)` The kernel does not count it.
pub fn processor_time() -> Result<u64, String> {
    const PATH: &str = "/proc/thread-self/schedstat";
    let text = fs::read_to_string(PATH).map_err(|error| format!("{PATH}: {error}"))?;
    text.split_whitespace()
        .next()
        .and_then(|first| first.parse().ok())
        .ok_or_else(|| format!("{PATH}: not understood: {text}"))
}

/// @brief Several measurements of the same thing, in millions of instructions
/// per second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    /// @brief The one in the middle.
    pub median: f64,
    /// @brief A quarter of them are below this one.
    pub low: f64,
    /// @brief A quarter of them are above this one.
    pub high: f64,
    /// @brief The slowest one.
    pub min: f64,
    /// @brief The fastest one.
    pub max: f64,
}

impl Speed {
    /// @brief Summarizes measurements.
    ///
    /// @param values The measurements, in any order.
    ///
    /// @return The summary, or `None` if there are none.
    pub fn of(mut values: Vec<f64>) -> Option<Self> {
        values.sort_by(f64::total_cmp);
        let at = |quarter: usize| {
            let position = (values.len().checked_sub(1)? * quarter).div_ceil(4);
            values.get(position).copied()
        };
        Some(Self {
            min: at(0)?,
            low: at(1)?,
            median: at(2)?,
            high: at(3)?,
            max: at(4)?,
        })
    }

    /// @brief Tells how far the middle half of the measurements reaches.
    ///
    /// @return A fraction of the median.
    pub fn spread(&self) -> f64 {
        (self.high - self.low) / self.median
    }
}

/// @brief Divides instructions by time.
///
/// @param instructions How many.
///
/// @param nanoseconds In how long.
///
/// @return Millions per second.
#[expect(
    clippy::cast_precision_loss,
    reason = "both are far below 2^52, and the result is printed with one decimal"
)]
pub fn rate(instructions: u64, nanoseconds: u64) -> f64 {
    instructions as f64 * 1e3 / nanoseconds.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::{Speed, processor_time, rate};

    #[test]
    fn the_summary_has_the_order_and_the_middle() {
        let speed = Speed::of(vec![5.0, 1.0, 4.0, 2.0, 3.0]).expect("there are five");
        let found = [speed.min, speed.low, speed.median, speed.high, speed.max];
        assert_eq!(
            found.map(|value| value.to_string()),
            ["1", "2", "3", "4", "5"]
        );
        assert!((speed.spread() - 2.0 / 3.0).abs() < 1e-9);
        assert_eq!(Speed::of(Vec::new()), None);
        let one = Speed::of(vec![7.0]).expect("there is one");
        assert!(one.spread().abs() < 1e-9);
    }

    #[test]
    fn a_thousand_instructions_in_a_microsecond_are_a_thousand_million() {
        assert!((rate(1000, 1000) - 1000.0).abs() < 1e-9);
        assert!(rate(1, 0) > 0.0);
    }

    #[test]
    fn the_processor_time_grows() {
        let before = processor_time().expect("the kernel counts it");
        let mut sum = 0_u64;
        for value in 0..50_000_000_u64 {
            sum = std::hint::black_box(sum.wrapping_add(value));
        }
        assert!(processor_time().expect("the kernel counts it") > before);
    }
}
