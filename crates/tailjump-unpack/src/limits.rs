/*
 * @file limits.rs
 * @brief What a sample can make the analysis spend.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What a sample can make the analysis spend.

use core::error::Error;
use core::fmt;

/// @brief The limits of an analysis. A hostile program chooses how much it
/// writes, how many layers it makes and how often it jumps into them, so each of
/// these has an end.
///
/// The instructions and the memory of the program have limits of their own, in
/// [`Budget`](tailjump_core::machine::Budget) and
/// [`Limits`](tailjump_core::mem::Limits). The snapshots hold pages of the
/// program alive, and those count in the second one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalysisLimits {
    /// @brief Bytes of the host to remember who wrote each byte. A page that
    /// was written takes a bit more than 4 KiB, and 8 KiB more once it is
    /// executed. The snapshots share what has not changed since, and in the
    /// worst case each one takes this again.
    pub shadow_bytes: usize,
    /// @brief The deepest layer whose code can be executed, at most
    /// [`Layer::DEEPEST`](crate::Layer::DEEPEST).
    pub layers: u8,
    /// @brief Candidates that are kept. When there are more, the worst ones are
    /// dropped and counted.
    pub candidates: usize,
    /// @brief Snapshots that are kept at once.
    pub snapshots: usize,
    /// @brief Snapshots that are taken in total. Each one copies tables, and a
    /// program could ask for one with every jump.
    pub captures: u32,
    /// @brief Instructions that are executed after a candidate, without going
    /// back to older code and without another candidate, before the analysis
    /// decides that there is nothing else to see.
    pub lookahead: u64,
    /// @brief Bytes of the program that a dump can have.
    pub dump_bytes: u64,
}

impl Default for AnalysisLimits {
    /// @brief Limits for a program of up to some tens of megabytes.
    ///
    /// @return The limits.
    fn default() -> Self {
        Self {
            shadow_bytes: 256 << 20,
            layers: 48,
            candidates: 64,
            snapshots: 4,
            captures: 1024,
            lookahead: 200_000_000,
            dump_bytes: 256 << 20,
        }
    }
}

/// @brief A limit of the analysis that was reached and that ends it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AnalysisLimit {
    /// @brief [`AnalysisLimits::shadow_bytes`].
    Shadow,
    /// @brief [`AnalysisLimits::layers`].
    Layers,
    /// @brief There were 65535 candidates. It cannot be changed.
    Candidates,
}

impl fmt::Display for AnalysisLimit {
    /// @brief Writes a sentence that explains which one it is.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Shadow => "the memory to remember who wrote each byte is exhausted",
            Self::Layers => "the program executed more layers of code than the limit",
            Self::Candidates => "the program jumped into new code more often than can be counted",
        })
    }
}

impl Error for AnalysisLimit {}
