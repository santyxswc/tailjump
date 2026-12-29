/*
 * @file candidate.rs
 * @brief The places where the program could start.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The places where the program could start.

use alloc::vec::Vec;

use tailjump_core::machine::{Transfer, TransferKind};

use crate::evidence::{Evidence, Group};
use crate::layer::Layer;
use crate::verdict::Doubt;

/// @brief Most instructions between a trampoline and what it leads to.
const TRAMPOLINE: u64 = 16;

/// @brief How execution left the code of a candidate for the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Departure {
    /// @brief Instructions between the two.
    pub instructions: u64,
    /// @brief The kind of branch, or `None` if it was not one.
    pub kind: Option<TransferKind>,
}

/// @brief What the analysis decided about a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standing {
    /// @brief The program starts here.
    Confirmed,
    /// @brief It is the best candidate, and that is not enough.
    Inconclusive(Doubt),
    /// @brief The analyst said that the program starts here.
    Chosen,
    /// @brief Another one is better.
    Superseded,
}

/// @brief Counters of the layer of a candidate and of the run, when execution
/// arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Before {
    /// @brief Frames of its layer, the one that starts with it included.
    pub frames: u32,
    /// @brief Frames of its layer that were written over.
    pub lost: u32,
    /// @brief Transitions to a layer that is less deep.
    pub backward: u64,
    /// @brief The deepest layer executed, that of the candidate included.
    pub deepest: u8,
    /// @brief Whether it is at the address that the analyst gave.
    pub chosen: bool,
    /// @brief The value of RSP.
    pub stack: u64,
}

/// @brief A moment in which execution arrived at generated code that had not
/// been executed since it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each one is a fact that does not depend on the others"
)]
pub struct Candidate {
    /// @brief Its number, from 1, in the order in which they appeared.
    pub id: u16,
    /// @brief The address.
    pub address: u64,
    /// @brief The layer of the code there.
    pub layer: Layer,
    /// @brief The layer of the code that was executed just before.
    pub from: Layer,
    /// @brief The branch that led here, or `None` if execution just continued
    /// from the instruction before.
    pub transfer: Option<Transfer>,
    /// @brief Instructions executed before arriving.
    pub executed: u64,
    /// @brief Whether it is how execution entered the layer: it came from
    /// another one, directly or through a trampoline.
    pub enters: bool,
    /// @brief Address of the last instruction that wrote code of that layer in
    /// that page. For what the kernel wrote it is the system call.
    pub writer: Option<u64>,
    /// @brief When that instruction wrote it: the number of the last candidate
    /// before, or 0. A candidate with this number or a lower one was there before
    /// the code was complete.
    pub written: Option<u16>,
    /// @brief Whether code that is older than the arrival was executed again
    /// later.
    pub returned: bool,
    /// @brief How execution went on to the next candidate, if there was one.
    pub left: Option<Departure>,
    /// @brief Whether a branch that is not a call went on later to new code
    /// where no program could start, with nothing left in the stack of what was
    /// put there since the arrival.
    pub passed_on: bool,
    /// @brief What speaks for it and against it.
    pub evidence: Vec<Evidence>,
    /// @brief The sum of the weights of the evidence.
    pub score: i32,
    /// @brief Whether the state of the program at that moment is still kept.
    pub snapshot: bool,
    /// @brief The decision.
    pub standing: Standing,
    /// @brief The counters when execution arrived.
    pub(crate) before: Before,
}

/// @brief What [`Candidate::rank`] gives.
pub(crate) type Rank = (bool, bool, i32, bool, u16);

impl Candidate {
    /// @brief Tells whether it looks like a trampoline: after a few
    /// instructions it jumped to the next candidate and nobody came back.
    ///
    /// A call does not count. It leaves an address to come back to, and it is
    /// what the start of a C program does after a few instructions.
    ///
    /// @return `true` if it does.
    #[must_use]
    pub fn is_trampoline(&self) -> bool {
        !self.returned
            && self.left.is_some_and(|left| {
                left.instructions <= TRAMPOLINE
                    && matches!(left.kind, Some(TransferKind::Jump | TransferKind::Return))
            })
    }

    /// @brief Tells whether there is evidence of a group for it.
    ///
    /// @param group The group.
    ///
    /// @return `true` if there is.
    #[must_use]
    pub fn has(&self, group: Group) -> bool {
        self.evidence
            .iter()
            .any(|evidence| evidence.signal.group == group && evidence.weight > 0)
    }

    /// @brief Orders the candidates by how much it matters to keep them.
    ///
    /// @return A key that is larger for the ones that matter more.
    pub(crate) fn rank(&self) -> Rank {
        let sum = self.score.saturating_add(i32::from(!self.returned));
        (
            self.before.chosen,
            self.score > 0,
            sum,
            self.enters,
            self.id,
        )
    }
}
