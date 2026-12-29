/*
 * @file evidence.rs
 * @brief What speaks for a candidate and against it, and who looks for it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief What speaks for a candidate and against it, and who looks for it.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use tailjump_core::cpu::Cpu;
use tailjump_core::machine::TransferKind;
use tailjump_core::mem::{Access, AddressSpace};

use crate::candidate::Candidate;

/// @brief What a piece of evidence is about.
///
/// Two pieces of the same group can have the same cause, so they confirm
/// nothing together. Two of different groups can.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Group {
    /// @brief The order in which code is executed.
    Flow,
    /// @brief What happened to the memory of the code and of who wrote it.
    Memory,
    /// @brief The state that a program expects when it starts.
    Start,
    /// @brief Something in memory says that the program starts there.
    Declared,
    /// @brief The instructions that are there.
    Code,
}

impl Group {
    /// @brief Tells whether it can say that a program starts.
    ///
    /// The order of execution and what happened to the memory say that the packer
    /// is over. Each function of the program that is executed later has that
    /// too, so they do not confirm anything without another group.
    ///
    /// @return `false` for [`Group::Flow`] and [`Group::Memory`].
    #[must_use]
    pub const fn is_about_starting(self) -> bool {
        !matches!(self, Self::Flow | Self::Memory)
    }
}

/// @brief A kind of evidence. It is data: whoever adds a strategy defines its
/// own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Signal {
    /// @brief A name for reports and for [`Weights`].
    pub name: &'static str,
    /// @brief What it is about.
    pub group: Group,
    /// @brief How much it counts unless [`Weights`] says otherwise. It is
    /// negative if it speaks against the candidate.
    pub weight: i32,
    /// @brief A sentence for whoever reads the report.
    pub meaning: &'static str,
}

/// @brief The code can be executed and not written.
///
/// It counts nothing unless [`Weights`] says so. Whoever writes code and then
/// protects it does so with each step: in the files of UPX it was found at the
/// second stage as often as at the original program.
pub const SEALED: Signal = Signal {
    name: "sealed",
    group: Group::Memory,
    weight: 0,
    meaning: "the code was written, and where it is executed it cannot be written",
};

/// @brief The code that wrote it is gone.
pub const WRITER_GONE: Signal = Signal {
    name: "writer_gone",
    group: Group::Memory,
    weight: 1,
    meaning: "the code that wrote it is not in memory any more",
};

/// @brief It is where the packer ends.
pub const LAST_TRANSITION: Signal = Signal {
    name: "last_transition",
    group: Group::Flow,
    weight: 2,
    meaning: "it is the last time that execution enters a layer, and it never goes back to older code",
};

/// @brief It only leads to another candidate.
pub const TRAMPOLINE: Signal = Signal {
    name: "trampoline",
    group: Group::Flow,
    weight: -2,
    meaning: "it jumps to the next candidate after a few instructions and is not executed again",
};

/// @brief The program was not complete when execution arrived.
///
/// Its weight is more than everything else together. What the program says of
/// itself can be a lie, and this was seen.
pub const INCOMPLETE: Signal = Signal {
    name: "incomplete",
    group: Group::Flow,
    weight: -10,
    meaning: "code that was written later took over from here, and nothing older was executed again",
};

/// @brief Execution went on to a better place to start.
///
/// It weighs nothing, and a candidate that has it is never confirmed
/// ([`Doubt::Contradicted`](crate::Doubt::Contradicted)).
pub const OVERTAKEN: Signal = Signal {
    name: "overtaken",
    group: Group::Flow,
    weight: 0,
    meaning: "execution left it for another place where a program could start, and nothing older was executed again",
};

/// @brief Two places could be the start, and nothing tells which one is.
///
/// The one before jumped here after a few instructions. That is what a
/// trampoline does, and also a program whose first instruction is a jump. It
/// weighs nothing, and a candidate that has it is never confirmed
/// ([`Doubt::Contradicted`](crate::Doubt::Contradicted)).
pub const AMBIGUOUS: Signal = Signal {
    name: "ambiguous",
    group: Group::Flow,
    weight: 0,
    meaning: "a place where a program could start too jumped here after a few instructions, and nothing says which one is the start",
};

/// @brief It went on to other code as a packer does, and not as a program.
///
/// A program that starts keeps its stack: what it calls is below an address to
/// come back to. A step of a packer leaves the stack as it found it, or higher,
/// because the program needs it. If no program could start where it went, what
/// it left there is not a start any more, or never was. It weighs nothing, and a
/// candidate that has it is never confirmed
/// ([`Doubt::Contradicted`](crate::Doubt::Contradicted)).
pub const PASSED_ON: Signal = Signal {
    name: "passed_on",
    group: Group::Flow,
    weight: 0,
    meaning: "it went on to other new code without a call and with nothing of its own left in the stack, as a step of a packer does",
};

/// @brief A piece of evidence that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Evidence {
    /// @brief What was found.
    pub signal: Signal,
    /// @brief How much it counts.
    pub weight: i32,
}

/// @brief Changes to the weights of the signals, by their name.
///
/// ```
/// use tailjump_unpack::evidence::{SEALED, Weights};
///
/// let weights = Weights::from([("sealed", 3)]);
/// assert_eq!(weights.of(&SEALED), 3);
/// assert_eq!(Weights::default().of(&SEALED), SEALED.weight);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Weights(BTreeMap<&'static str, i32>);

impl Weights {
    /// @brief Gives the weight of a signal.
    ///
    /// @param signal The signal.
    ///
    /// @return The weight.
    #[must_use]
    pub fn of(&self, signal: &Signal) -> i32 {
        self.0.get(signal.name).copied().unwrap_or(signal.weight)
    }

    /// @brief Gives their weight to some signals.
    ///
    /// @param signals The signals.
    ///
    /// @return The evidence.
    pub(crate) fn weigh(&self, signals: &[Signal]) -> Vec<Evidence> {
        signals
            .iter()
            .map(|signal| Evidence {
                signal: *signal,
                weight: self.of(signal),
            })
            .collect()
    }
}

impl<const N: usize> From<[(&'static str, i32); N]> for Weights {
    /// @brief Makes a table.
    ///
    /// @param weights The names of the signals and their weights.
    ///
    /// @return The table.
    fn from(weights: [(&'static str, i32); N]) -> Self {
        Self(BTreeMap::from(weights))
    }
}

/// @brief The program at the moment in which execution arrives at a candidate.
/// The instruction there has not been executed.
#[derive(Debug, Clone, Copy)]
pub struct Scene<'a> {
    /// @brief The candidate. It has no evidence yet.
    pub candidate: &'a Candidate,
    /// @brief The registers.
    pub cpu: &'a Cpu,
    /// @brief The memory.
    pub space: &'a AddressSpace,
    /// @brief Address where the analysis started, the entry point of the packed
    /// file.
    pub start: u64,
}

/// @brief What is known when the run is over.
#[derive(Debug, Clone, Copy)]
pub struct Trace<'a> {
    /// @brief The candidates that were kept, in order.
    pub candidates: &'a [Candidate],
    /// @brief Instructions executed in total.
    pub executed: u64,
    /// @brief Whether the run ended because the program did, or because nothing
    /// happened for a long time. Otherwise it was interrupted.
    pub complete: bool,
}

/// @brief Looks for one kind of evidence.
///
/// It is asked about every candidate, first when execution arrives and again
/// when the run is over. What it adds is weighed by the session.
pub trait OepStrategy {
    /// @brief Looks at the program when execution arrives.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives what speaks for the candidate or against it.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let _ = (scene, found);
    }

    /// @brief Looks at what happened after the arrival.
    ///
    /// @param candidate The candidate.
    ///
    /// @param trace The rest of the run.
    ///
    /// @param\[out\] found Receives what speaks for the candidate or against it.
    fn in_hindsight(&self, candidate: &Candidate, trace: &Trace<'_>, found: &mut Vec<Signal>) {
        let _ = (candidate, trace, found);
    }
}

/// @brief Finds [`SEALED`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Sealed;

impl OepStrategy for Sealed {
    /// @brief Looks at the permissions of the mapping. The code was written, so
    /// if it cannot be written there now, they changed or it was written
    /// through another mapping.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signal.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let sealed = scene
            .space
            .mapping_at(scene.candidate.address)
            .map(|mapping| mapping.permissions)
            .is_some_and(|access| access.allow(Access::Execute) && !access.allow(Access::Write));
        if sealed {
            found.push(SEALED);
        }
    }
}

/// @brief Finds [`WRITER_GONE`].
#[derive(Debug, Clone, Copy, Default)]
pub struct WriterGone;

impl OepStrategy for WriterGone {
    /// @brief Looks for the instruction that wrote the code.
    ///
    /// @param scene The program.
    ///
    /// @param\[out\] found Receives the signal.
    fn on_arrival(&self, scene: &Scene<'_>, found: &mut Vec<Signal>) {
        let writer = scene.candidate.writer;
        if writer.is_some_and(|writer| scene.space.mapping_at(writer).is_none()) {
            found.push(WRITER_GONE);
        }
    }
}

/// @brief Finds [`LAST_TRANSITION`], [`TRAMPOLINE`], [`INCOMPLETE`],
/// [`OVERTAKEN`], [`AMBIGUOUS`] and [`PASSED_ON`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Transitions;

impl Transitions {
    /// @brief Instructions after which a run that was interrupted says as much
    /// as one that was not.
    const ENOUGH: u64 = 10_000;

    /// @brief Tells whether something besides the stack says that a program
    /// starts there.
    ///
    /// A jump leaves the stack as it was, so what the stack says is true of both
    /// ends of it. What is declared and what the code looks like are not.
    ///
    /// @param candidate The candidate.
    ///
    /// @return `true` if something does.
    fn is_identified(candidate: &Candidate) -> bool {
        candidate.has(Group::Declared) || candidate.has(Group::Code)
    }

    /// @brief Tells whether a candidate and the one after it are both ends of a
    /// jump that a program could start with.
    ///
    /// @param first The candidate that jumps.
    ///
    /// @param next Where execution went.
    ///
    /// @return `true` if both have the state of a start, the first one is left
    /// after a few instructions, and the code of the second one was there and is
    /// of its layer or of an older one. The last jump of a packer into a newer
    /// layer is not that.
    fn is_split_start(first: &Candidate, next: &Candidate) -> bool {
        first.is_trampoline()
            && first.has(Group::Start)
            && next.has(Group::Start)
            && next.layer <= first.layer
            && next.written.is_some_and(|written| written < first.id)
    }

    /// @brief Finds the last time that execution went to a place where a program
    /// can start, and was not followed by older code.
    ///
    /// That is another layer, or one where the state is that of a start. A
    /// program can be in several layers whose functions go from one to the other,
    /// and none of them is a start. So these do not count, if the code was there
    /// when the last place that counts was reached:
    ///
    /// * a call, or going on to the next instruction. A call leaves an address
    ///   where the arguments of the program should be;
    /// * any arrival, if that last place had the state of a start and this one
    ///   does not: it is a part of the program that started;
    /// * a jump that the program starts with ([`Self::is_split_start`]), if
    ///   something says that it starts before the jump and nothing says that it
    ///   starts after it;
    /// * going on to the next instruction with the state still untouched.
    ///
    /// @param candidates The candidates, in order.
    ///
    /// @return The candidate, or `None` if there is none.
    fn last(candidates: &[Candidate]) -> Option<&Candidate> {
        let stay = candidates
            .iter()
            .filter(|candidate| {
                let start = candidate.has(Group::Start) && Self::is_identified(candidate);
                start || !candidate.is_trampoline()
            })
            .filter(|candidate| !candidate.returned);
        stay.fold(None, |last: Option<&Candidate>, candidate| {
            let starts = candidate.has(Group::Start);
            let kind = candidate.transfer.map(|transfer| transfer.kind);
            let inside = last.is_some_and(|last| {
                candidate.written.is_some_and(|written| written < last.id)
                    && match kind {
                        None => !starts || last.has(Group::Start),
                        Some(TransferKind::Call) => !starts,
                        Some(_) => {
                            let jumped = Self::is_split_start(last, candidate)
                                && !Self::is_identified(candidate);
                            last.has(Group::Start) && (!starts || jumped)
                        }
                    }
            });
            if inside || !(candidate.enters || starts) {
                last
            } else {
                Some(candidate)
            }
        })
    }

    /// @brief Looks for what the last transition says against a candidate that
    /// is before it.
    ///
    /// @param candidate The candidate.
    ///
    /// @param last Where execution went for good.
    ///
    /// @return The signal, or `None` if nothing speaks against it.
    fn against(candidate: &Candidate, last: &Candidate) -> Option<Signal> {
        if last.id <= candidate.id {
            return None;
        }
        let called = last
            .transfer
            .is_some_and(|transfer| transfer.kind == TransferKind::Call);
        let later = last.written.is_some_and(|written| written >= candidate.id);
        if later && !called && !candidate.returned {
            return Some(INCOMPLETE);
        }
        let starts = last.has(Group::Start);
        // The start of a program can be a jump to the rest of it.
        let jumps = candidate.is_trampoline()
            && candidate.layer == last.layer
            && (candidate.has(Group::Start) || !starts)
            && !(Self::is_identified(candidate) && Self::is_identified(last));
        (!jumps && (starts || !called)).then_some(OVERTAKEN)
    }
}

impl OepStrategy for Transitions {
    /// @brief Compares the candidate with the last one that enters a layer and is
    /// not followed by older code.
    ///
    /// @param candidate The candidate.
    ///
    /// @param trace The rest of the run.
    ///
    /// @param\[out\] found Receives the signals.
    fn in_hindsight(&self, candidate: &Candidate, trace: &Trace<'_>, found: &mut Vec<Signal>) {
        let last = Self::last(trace.candidates);
        if candidate.is_trampoline() && last.is_none_or(|last| last.id != candidate.id) {
            found.push(TRAMPOLINE);
        }
        let before = trace
            .candidates
            .iter()
            .find(|before| before.id.checked_add(1) == Some(candidate.id));
        if before.is_some_and(|before| {
            Self::is_split_start(before, candidate)
                && !Self::is_identified(before)
                && !Self::is_identified(candidate)
        }) {
            found.push(AMBIGUOUS);
        }
        // The other two say more, and with them it is not confirmed either.
        let against = last.and_then(|last| Self::against(candidate, last));
        found.extend(against.or(candidate.before.passed_on.then_some(PASSED_ON)));
        let Some(last) = last else {
            return;
        };
        let stretch = trace.executed.saturating_sub(candidate.executed);
        if last.id == candidate.id && (trace.complete || stretch >= Self::ENOUGH) {
            found.push(LAST_TRANSITION);
        }
    }
}

/// @brief The strategies that are valid for any system and file format.
///
/// @return Them.
#[must_use]
pub fn neutral_strategies() -> Vec<Box<dyn OepStrategy>> {
    let strategies: [Box<dyn OepStrategy>; 3] = [
        Box::new(Sealed),
        Box::new(WriterGone),
        Box::new(Transitions),
    ];
    Vec::from(strategies)
}
