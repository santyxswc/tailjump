/*
 * @file causes.rs
 * @brief Why each group that is not all right is not.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 1.0.0
 * @copyright Apache-2.0
 */

//! @brief Why each group that is not all right is not.

/// @brief A group of packed programs that is not solved: the heading of its
/// table, the cells that name it, and the cause.
pub type Cause = (&'static str, &'static [&'static str], &'static str);

/// @brief What the libraries lack, whatever packed them.
const LIBRARY: &str = "The dynamic linker calls the stub of a library from `DT_INIT`, and the emulator does not do what the linker does before";

/// @brief Two places look like a start.
const CONTRADICTED: &str = "Inconclusive when the step says that it is the start with its stack and with the header or `AT_ENTRY`: nothing that was seen tells the two starts apart";

/// @brief One of the programs has no sign of a start at all.
const UNSIGNED: &str = "One of the five programs does not begin as programs do. Without a valid stack nothing says that it starts, so all of its files are inconclusive";

/// @brief The heading of the programs packed with lies.
const LIES: &str = "Packed by toypack, with lies";

/// @brief Every group of packed programs that is not solved.
pub const PACKED: [Cause; 9] = [
    ("Libraries", &["4.2.4"], LIBRARY),
    ("Libraries", &["5.0.0"], LIBRARY),
    ("Libraries", &["5.3.1"], LIBRARY),
    (
        LIES,
        &[
            "before it is written",
            "without header, `AT_ENTRY` and `AT_PAGESZ`",
        ],
        UNSIGNED,
    ),
    (
        LIES,
        &["before it is written", "the same, with its stack moved"],
        UNSIGNED,
    ),
    (
        LIES,
        &["after it is complete", "without header and `AT_ENTRY`"],
        CONTRADICTED,
    ),
    (
        LIES,
        &["after it is complete", "the same, written by two layers"],
        CONTRADICTED,
    ),
    (
        LIES,
        &[
            "after it is complete",
            "without header, `AT_ENTRY` and `AT_PAGESZ`",
        ],
        "The program has no valid stack and was complete before the step. The step is not confirmed, because it leaves the stack as it found it, and nothing seen says that the program starts where it does",
    ),
    (
        LIES,
        &["after it is complete", "the same, with its stack moved"],
        "**The 60 that are wrong and confirmed.** The step has the stack or the first instruction of a start, the program has no sign of one, and with the stack moved it looks like a function that the step called. The other 20 lie only with the header and `AT_ENTRY`, which count for nothing without the stack",
    ),
];

/// @brief The techniques that need something that ADR 0001 leaves out of 1.0:
/// AVX, x87, code of 32 bits, signals that are delivered, processes and threads.
pub const OUT_OF_SCOPE: [&str; 8] = [
    "old-processor",
    "x87",
    "int80",
    "trap",
    "single-step",
    "fault",
    "child",
    "thread",
];
