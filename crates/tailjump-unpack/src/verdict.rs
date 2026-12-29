/*
 * @file verdict.rs
 * @brief Decides between the candidates, and names the kind of packer.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Decides between the candidates, and names the kind of packer.

use alloc::collections::BTreeSet;
use core::fmt;

use crate::candidate::{Candidate, Standing};
use crate::evidence::{AMBIGUOUS, Group, OVERTAKEN, PASSED_ON};
use crate::tracker::Tracker;

/// @brief Why the best candidate is not confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Doubt {
    /// @brief There is no evidence of two different groups, or none says that a
    /// program starts ([`Group::is_about_starting`]).
    LittleEvidence,
    /// @brief Another candidate has the same score.
    Tie,
    /// @brief There is another place where a program could start. Execution went
    /// on to it for good, or came from it, and nothing says which one it is. It
    /// is also what a step of a packer does when it leaves the stack as it found
    /// it ([`PASSED_ON`]).
    Contradicted,
    /// @brief The snapshot of that moment was dropped, so it cannot be dumped.
    NoSnapshot,
    /// @brief The analysis is not over.
    Unfinished,
}

impl fmt::Display for Doubt {
    /// @brief Writes a sentence that explains it.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LittleEvidence => "there are no two independent pieces of evidence with one about how a program starts",
            Self::Tie => "another candidate has the same score",
            Self::Contradicted => {
                "execution went from one place where a program could start to another, and nothing says which one it is"
            }
            Self::NoSnapshot => "the state of the program at that moment was not kept",
            Self::Unfinished => "the analysis is not over",
        })
    }
}

/// @brief The answer of an analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Verdict {
    /// @brief The program starts at this candidate: at least two independent
    /// pieces of evidence say so, and no other one is as good.
    Confirmed {
        /// @brief Its number.
        candidate: u16,
    },
    /// @brief This one is the best, and that is not enough.
    Inconclusive {
        /// @brief Its number.
        candidate: u16,
        /// @brief What is missing.
        doubt: Doubt,
    },
    /// @brief The analyst said that the program starts at this candidate. The
    /// evidence was not asked.
    Chosen {
        /// @brief Its number.
        candidate: u16,
    },
    /// @brief The program never executed code that it had written.
    NothingGenerated,
}

impl Verdict {
    /// @brief Gives the best candidate.
    ///
    /// @return Its number, or `None` if there is no candidate.
    #[must_use]
    pub const fn candidate(self) -> Option<u16> {
        match self {
            Self::Confirmed { candidate }
            | Self::Chosen { candidate }
            | Self::Inconclusive { candidate, .. } => Some(candidate),
            Self::NothingGenerated => None,
        }
    }
}

/// @brief Decides, and writes the decision in each candidate.
///
/// @param\[in,out\] candidates The candidates, with all the evidence.
///
/// @return The verdict.
pub(crate) fn decide(candidates: &mut [Candidate]) -> Verdict {
    let best = candidates
        .iter()
        .max_by_key(|candidate| (candidate.before.chosen, candidate.score, candidate.id))
        .map(|best| (best.id, best.score));
    let Some((id, score)) = best else {
        return Verdict::NothingGenerated;
    };
    let tie = candidates
        .iter()
        .any(|candidate| candidate.id != id && candidate.score == score);
    let mut verdict = Verdict::NothingGenerated;
    for candidate in candidates {
        if candidate.id != id {
            candidate.standing = Standing::Superseded;
            continue;
        }
        if candidate.before.chosen && candidate.snapshot {
            candidate.standing = Standing::Chosen;
            verdict = Verdict::Chosen { candidate: id };
            continue;
        }
        let groups: BTreeSet<Group> = candidate
            .evidence
            .iter()
            .filter(|evidence| evidence.weight > 0)
            .map(|evidence| evidence.signal.group)
            .collect();
        let doubt = if candidate.before.chosen {
            Some(Doubt::NoSnapshot)
        } else if groups.len() < 2 || groups.iter().all(|group| !group.is_about_starting()) {
            Some(Doubt::LittleEvidence)
        } else if tie {
            Some(Doubt::Tie)
        } else if candidate
            .evidence
            .iter()
            .any(|evidence| [OVERTAKEN, AMBIGUOUS, PASSED_ON].contains(&evidence.signal))
        {
            Some(Doubt::Contradicted)
        } else if !candidate.snapshot {
            Some(Doubt::NoSnapshot)
        } else {
            None
        };
        candidate.standing = doubt.map_or(Standing::Confirmed, Standing::Inconclusive);
        verdict = doubt.map_or(Verdict::Confirmed { candidate: id }, |doubt| {
            Verdict::Inconclusive {
                candidate: id,
                doubt,
            }
        });
    }
    verdict
}

/// @brief The types of packer of Ugarte-Pedrero et al., "SoK: Deep Packer
/// Inspection" (IEEE S&P 2015), section II.
///
/// It describes what was seen in one run, if the program starts at the chosen
/// candidate. The paper decides between the types by looking at whole traces,
/// partly by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PackerType {
    /// @brief One unpacking routine runs before the program.
    I,
    /// @brief Several layers of unpacking routines, one after the other.
    II,
    /// @brief The unpacking routines are not in a straight line: execution goes
    /// back to earlier layers before the program starts.
    III,
    /// @brief The program is complete when it starts, and code of the packer is
    /// executed after that.
    IV,
    /// @brief The program is unpacked in pieces while it runs, and they stay.
    V,
    /// @brief The program is unpacked in pieces, and each one is written over
    /// after it was executed.
    VI,
}

impl fmt::Display for PackerType {
    /// @brief Writes the number as the paper does.
    ///
    /// @param f Destination.
    ///
    /// @return The result of writing.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::I => "I",
            Self::II => "II",
            Self::III => "III",
            Self::IV => "IV",
            Self::V => "V",
            Self::VI => "VI",
        })
    }
}

/// @brief Names the kind of packer.
///
/// @param candidate Where the program starts.
///
/// @param tracker What was seen.
///
/// @return The type.
pub(crate) fn classify(candidate: &Candidate, tracker: &Tracker) -> PackerType {
    let before = candidate.before;
    let (frames, lost) = tracker.frames(candidate.layer);
    let more = frames.saturating_sub(before.frames);
    let lost = lost.saturating_sub(before.lost);
    if candidate.returned && more > 0 {
        if lost >= more {
            PackerType::VI
        } else {
            PackerType::V
        }
    } else if candidate.returned {
        PackerType::IV
    } else if before.backward > 0 {
        PackerType::III
    } else if before.deepest > 1 {
        PackerType::II
    } else {
        PackerType::I
    }
}
