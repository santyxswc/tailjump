/*
 * @file limits.rs
 * @brief Detects the address space limits of the machine that runs the test.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief The task size and the minimum address decide which files the kernel
//! kills, and both differ between machines.

use std::fs;

use tailjump_elf::LoadLimits;

/// @brief Task size of a 64-bit process with four-level page tables.
pub const TASK_SIZE_47: u64 = (1 << 47) - 4096;
/// @brief Task size of a 64-bit process with five-level page tables.
pub const TASK_SIZE_56: u64 = (1 << 56) - 4096;

/// @brief Task size according to the text of `/proc/cpuinfo`.
///
/// The kernel shows the `la57` flag only while it uses five-level paging.
///
/// @param cpuinfo Contents of the file.
///
/// @return [`TASK_SIZE_56`] if a `flags` line has the word `la57`, otherwise
/// [`TASK_SIZE_47`].
fn task_size(cpuinfo: &str) -> u64 {
    let five_levels = cpuinfo
        .lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(key, _)| key.trim() == "flags")
        .any(|(_, flags)| flags.split_whitespace().any(|flag| flag == "la57"));
    if five_levels {
        TASK_SIZE_56
    } else {
        TASK_SIZE_47
    }
}

/// @brief Limits from the texts of the two files that describe them.
///
/// @param cpuinfo Contents of `/proc/cpuinfo`.
///
/// @param minimum Contents of `/proc/sys/vm/mmap_min_addr`.
///
/// @return The limits.
///
/// @retval `Err` The minimum address is not a number.
fn from_texts(cpuinfo: &str, minimum: &str) -> Result<LoadLimits, String> {
    Ok(LoadLimits {
        page_size: 4096,
        task_size: task_size(cpuinfo),
        // A constant of x86-64, whatever the paging.
        map_window: TASK_SIZE_47,
        minimum_address: minimum
            .trim()
            .parse()
            .map_err(|e| format!("vm.mmap_min_addr: {e}"))?,
    })
}

/// @brief Limits of this machine, as far as they can be read without privileges.
///
/// @return The limits.
///
/// @retval `Err` A file cannot be read or does not have the expected form.
pub fn detect() -> Result<LoadLimits, String> {
    let read = |path: &str| fs::read_to_string(path).map_err(|e| format!("{path}: {e}"));
    from_texts(
        &read("/proc/cpuinfo")?,
        &read("/proc/sys/vm/mmap_min_addr")?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief The flag selects the large task size.
    #[test]
    fn five_level_paging() {
        let cpuinfo = "processor\t: 0\nflags\t\t: fpu la57 sse\n";
        assert_eq!(task_size(cpuinfo), TASK_SIZE_56);
    }

    /// @brief Without the flag the task size has 47 bits.
    #[test]
    fn four_level_paging() {
        assert_eq!(task_size("flags\t\t: fpu sse\n"), TASK_SIZE_47);
        assert_eq!(task_size(""), TASK_SIZE_47);
    }

    /// @brief Only the whole word in a `flags` line counts.
    #[test]
    fn la57_inside_another_word() {
        let cpuinfo = "model name\t: la57\nflags\t\t: fpu la57x xla57 sse\nbugs\t\t: la57\n";
        assert_eq!(task_size(cpuinfo), TASK_SIZE_47);
    }

    /// @brief Both files end up in the limits.
    #[test]
    fn limits_from_texts() {
        let expected = LoadLimits {
            page_size: 4096,
            task_size: TASK_SIZE_56,
            map_window: TASK_SIZE_47,
            minimum_address: 4096,
        };
        assert_eq!(from_texts("flags: la57", "4096\n"), Ok(expected));
        assert!(from_texts("", "x").is_err());
    }
}
