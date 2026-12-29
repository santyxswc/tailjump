/*
 * @file evidence.rs
 * @brief Which evidence tells the entry point from the rest.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Which evidence tells the entry point from the rest, and what the
//! verdicts would be without some of it.

use std::collections::{BTreeMap, BTreeSet};

use tailjump::{CandidateRecord, UnpackVerdict};

use super::Cell;

/// @brief How often a signal was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Found {
    /// @brief At a candidate before the entry point, a step of the packer.
    pub before: usize,
    /// @brief At the entry point.
    pub start: usize,
    /// @brief At a candidate after it, code of the program.
    pub after: usize,
}

/// @brief Counts where each signal was found.
///
/// @param cells The results. Only those whose entry point is right count.
///
/// @return The number of candidates, and the signals by name with their group.
pub fn signals(cells: &[&Cell]) -> (Found, BTreeMap<&'static str, (&'static str, Found)>) {
    let mut all = Found::default();
    let mut signals = BTreeMap::new();
    for cell in cells {
        let UnpackVerdict::Confirmed { candidate, .. } = cell.found.verdict else {
            continue;
        };
        if !cell.start {
            continue;
        }
        let add = |found: &mut Found, id: u16| match id.cmp(&candidate) {
            std::cmp::Ordering::Less => found.before += 1,
            std::cmp::Ordering::Equal => found.start += 1,
            std::cmp::Ordering::Greater => found.after += 1,
        };
        for record in &cell.found.candidates {
            add(&mut all, record.id);
            for evidence in &record.evidence {
                let entry = signals.entry(evidence.name);
                let (_, found) = entry.or_insert((evidence.group, Found::default()));
                add(found, record.id);
            }
        }
    }
    (all, signals)
}

/// @brief What a verdict is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Worth {
    /// @brief It is confirmed at the entry point.
    Right,
    /// @brief It is not confirmed.
    Unknown,
    /// @brief It is confirmed at another address.
    Wrong,
}

/// @brief Decides again with the rule of the engine, without some evidence.
///
/// It does not know which snapshots there would be.
///
/// @param candidates The candidates.
///
/// @param start Number of the one that is the entry point.
///
/// @param without The groups that do not count.
///
/// @return What the verdict would be worth.
pub fn again(candidates: &[CandidateRecord], start: u16, without: &[&str]) -> Worth {
    let judged: Vec<(i32, u16, usize)> = candidates
        .iter()
        .map(|candidate| {
            let evidence = candidate.evidence.iter();
            let left: Vec<_> = evidence
                .filter(|evidence| !without.contains(&evidence.group))
                .collect();
            let score = left.iter().map(|evidence| evidence.weight).sum();
            let groups: BTreeSet<&str> = left
                .iter()
                .filter(|evidence| evidence.weight > 0)
                .map(|evidence| evidence.group)
                .collect();
            let contradicted = left
                .iter()
                .any(|evidence| ["overtaken", "ambiguous", "passed_on"].contains(&evidence.name));
            // The engine tells a start that jumps from a trampoline by these.
            let identified = ["declared", "code"].iter().any(|one| groups.contains(one));
            let contradicted = contradicted || (candidate.trampoline && !identified);
            let starts = ["declared", "start", "code"]
                .iter()
                .any(|one| groups.contains(one));
            // One group is not enough for a verdict, and these are not either.
            let groups = if contradicted || !starts {
                0
            } else {
                groups.len()
            };
            (score, candidate.id, groups)
        })
        .collect();
    let Some(&(score, id, groups)) = judged.iter().max() else {
        return Worth::Unknown;
    };
    let tie = judged.iter().filter(|judged| judged.0 == score).count() > 1;
    if groups < 2 || tie {
        Worth::Unknown
    } else if id == start {
        Worth::Right
    } else {
        Worth::Wrong
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tailjump::{UnpackOptions, unpack};

    #[test]
    fn a_verdict_changes_with_the_evidence() {
        // It writes exit(0) and jumps to it: `start_stack` and
        // `last_transition`.
        use tailjump_elf::{Header, Segment};
        let header = Header {
            e_entry: 0x40_0078,
            e_phnum: 1,
            ..Header::default()
        };
        let segment = Segment {
            p_type: 1,
            p_flags: 7,
            p_vaddr: 0x40_0000,
            p_filesz: 145,
            p_memsz: 512,
            ..Segment::default()
        };
        let code = b"\x48\xb8\x6a\x3c\x58\x31\xff\x0f\x05\x90\x48\x89\x04\x25\xc0\0\x40\0\
            \xb9\xc0\0\x40\0\xff\xe1";
        let file = [&header.to_bytes()[..], &segment.to_bytes(), code].concat();
        let found = unpack(&file, &UnpackOptions::default()).expect("it starts");
        let candidates = found.candidates;
        assert_eq!(again(&candidates, 1, &[]), Worth::Right);
        assert_eq!(again(&candidates, 2, &[]), Worth::Wrong);
        assert_eq!(again(&candidates, 1, &["flow"]), Worth::Unknown);
        assert_eq!(again(&[], 1, &[]), Worth::Unknown);
        let twice = [candidates.clone(), candidates].concat();
        assert_eq!(again(&twice, 1, &[]), Worth::Unknown);
    }
}
