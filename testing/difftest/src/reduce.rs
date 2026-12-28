/*
 * @file reduce.rs
 * @brief Makes a failing case smaller.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Makes a failing case smaller.

use crate::{Case, FLAGS_ALWAYS_SET, Flag, INITIAL_MXCSR, REGISTER_NAMES};

/// @brief Removes from a case what is not needed for it to fail.
///
/// One thing is changed at a time: a register becomes zero, or all the vector
/// registers, a flag is cleared, a
/// patch is removed, the filling becomes zeros. A change stays if the case still
/// fails, and it is repeated until nothing can be removed. The instruction
/// and its address stay the same.
///
/// @param case The case.
///
/// @param fails Tells whether a case fails in the way that is being looked at.
///
/// @return The smallest case that was found.
pub fn reduce(case: &Case, mut fails: impl FnMut(&Case) -> bool) -> Case {
    let mut smallest = case.clone();
    loop {
        let before = smallest.clone();
        for change in changes(&smallest) {
            let mut candidate = smallest.clone();
            change.apply(&mut candidate);
            if candidate != smallest && fails(&candidate) {
                smallest = candidate;
            }
        }
        if smallest == before {
            return smallest;
        }
    }
}

/// @brief One way to make a case simpler.
enum Change {
    /// @brief A register becomes zero.
    Register(usize),
    /// @brief All the vector registers become zero, and MXCSR its initial value.
    Vectors,
    /// @brief A vector register becomes zero.
    Vector(usize),
    /// @brief The bases of the segments become zero.
    Bases,
    /// @brief A flag becomes zero.
    Flag(Flag),
    /// @brief All the flags become zero.
    Flags,
    /// @brief The memory is full of zeros.
    Fill,
    /// @brief A patch is removed. They are numbered from the last one.
    Patch(usize),
}

/// @brief Lists the ways to make a case simpler.
///
/// @param case The case.
///
/// @return The changes, those that remove more first.
fn changes(case: &Case) -> Vec<Change> {
    let mut changes = vec![Change::Fill, Change::Vectors, Change::Bases, Change::Flags];
    changes.extend((0..case.patches.len()).rev().map(Change::Patch));
    changes.extend((0..REGISTER_NAMES.len()).map(Change::Register));
    changes.extend((0..case.cpu.xmm.len()).map(Change::Vector));
    changes.extend(Flag::ALL.map(Change::Flag));
    changes
}

impl Change {
    /// @brief Changes a case.
    ///
    /// @param case The case.
    fn apply(&self, case: &mut Case) {
        match self {
            Self::Register(index) => case.cpu.gpr[*index] = 0,
            Self::Vectors => {
                case.cpu.xmm = [0; 16];
                case.cpu.mxcsr = INITIAL_MXCSR;
            }
            Self::Vector(index) => case.cpu.xmm[*index] = 0,
            Self::Bases => (case.cpu.fs_base, case.cpu.gs_base) = (0, 0),
            Self::Flag(flag) => case.cpu.rflags &= !flag.bit(),
            Self::Flags => case.cpu.rflags = FLAGS_ALWAYS_SET,
            Self::Fill => case.fill = 0,
            Self::Patch(index) => {
                if *index < case.patches.len() {
                    case.patches.remove(*index);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Generator;

    #[test]
    fn only_what_matters_is_left() {
        let case = Generator::new(1).case("scas", 0).unwrap();
        let mut start = case.clone();
        start.cpu.gpr[3] = 77;
        start.cpu.rflags |= Flag::Pf.bit() | Flag::Zf.bit();
        let fails = |case: &Case| case.cpu.gpr[3] != 0 && case.cpu.rflags & Flag::Pf.bit() != 0;
        let small = reduce(&start, fails);
        let mut expected = Case {
            fill: 0,
            patches: Vec::new(),
            ..case.clone()
        };
        expected.cpu = crate::CpuState {
            rip: case.cpu.rip,
            rflags: FLAGS_ALWAYS_SET | Flag::Pf.bit(),
            ..crate::CpuState::default()
        };
        expected.cpu.gpr[3] = 77;
        assert_eq!(small, expected);
    }

    #[test]
    fn a_case_that_needs_everything_stays_the_same() {
        let case = Generator::new(1).case("add", 5).unwrap();
        assert_eq!(reduce(&case, |other| *other == case), case);
    }
}
