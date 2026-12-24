/*
 * @file compare.rs
 * @brief The verdict of the parser and the rules that compare it with what the
 *        kernel did.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Comparison rules of the differential test.

use tailjump_elf::{LoadLimits, parse};

use super::cases::Expected;
use super::runner::Measurement;

/// @brief Number of `SIGSEGV`.
const SIGSEGV: i32 = 11;

/// @brief What the crate says about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// @brief `execve` returns this error number.
    Refusal(i32),
    /// @brief The kernel kills the process while loading it.
    LoadFailure {
        /// @brief Whether the file names an interpreter.
        interpreter: bool,
        /// @brief Description of the failure.
        reason: String,
    },
    /// @brief The headers predict no failure.
    Accepted {
        /// @brief Whether the file names an interpreter.
        interpreter: bool,
    },
}

/// @brief Asks the crate for its verdict.
///
/// @param data Contents of the file.
///
/// @param limits Address space of this machine.
///
/// @return The verdict.
pub fn verdict(data: &[u8], limits: &LoadLimits) -> Verdict {
    match parse(data) {
        Err(refusal) => Verdict::Refusal(refusal.errno().code()),
        Ok(elf) => {
            let interpreter = elf.interpreter().is_some();
            match elf.load_check(limits) {
                Ok(()) => Verdict::Accepted { interpreter },
                Err(failure) => Verdict::LoadFailure {
                    interpreter,
                    reason: failure.to_string(),
                },
            }
        }
    }
}

/// @brief The class of one comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// @brief Both refuse with this error number.
    Refusal(i32),
    /// @brief The predicted kill happened.
    Killed,
    /// @brief The crate accepts and the exec completed.
    Loads,
    /// @brief The outcome depends on the interpreter file and is not compared.
    Interpreter,
    /// @brief The crate accepts and the kernel killed. Not a failure: it can
    /// depend on where the kernel places a position-independent image.
    AcceptedButKilled,
    /// @brief The kernel contradicts the crate; the rule that was broken.
    Contradiction(&'static str),
}

/// @brief Applies the rules.
///
/// @param verdict What the crate says.
///
/// @param measured What the kernel did.
///
/// @return The class of the file.
pub fn compare(verdict: &Verdict, measured: Measurement) -> Class {
    // The exec did not complete and the process died with SIGSEGV.
    let killed = measured
        == Measurement::Signal {
            exec: false,
            signal: SIGSEGV,
        };
    let completed = matches!(
        measured,
        Measurement::Signal { exec: true, .. } | Measurement::Exit { exec: true, .. }
    );
    match (verdict, measured) {
        (Verdict::Refusal(expected), Measurement::Errno(errno)) if *expected == errno => {
            Class::Refusal(errno)
        }
        (Verdict::Refusal(_), _) => {
            Class::Contradiction("the crate refuses and the kernel does not answer that errno")
        }
        (
            Verdict::Accepted { interpreter: true }
            | Verdict::LoadFailure {
                interpreter: true, ..
            },
            Measurement::Errno(_),
        ) => Class::Interpreter,
        (_, Measurement::Errno(_)) => {
            Class::Contradiction("the crate accepts and the kernel returns an errno")
        }
        (Verdict::LoadFailure { .. }, _) if killed => Class::Killed,
        (Verdict::LoadFailure { .. }, _) => {
            Class::Contradiction("the crate predicts a load failure and the kernel does not kill")
        }
        (Verdict::Accepted { .. }, _) if completed => Class::Loads,
        (Verdict::Accepted { interpreter: true }, _) if killed => Class::Interpreter,
        (Verdict::Accepted { interpreter: false }, _) if killed => Class::AcceptedButKilled,
        (Verdict::Accepted { .. }, _) => {
            Class::Contradiction("the exec neither completed nor failed in a known way")
        }
    }
}

/// @brief Whether the kernel did what was predicted for a hand-written case.
///
/// @param expected The prediction.
///
/// @param measured What the kernel did.
///
/// @return `true` if they agree.
pub fn fulfills(expected: Expected, measured: Measurement) -> bool {
    measured
        == match expected {
            Expected::Exit(status) => Measurement::Exit { exec: true, status },
            Expected::Crash => Measurement::Signal {
                exec: true,
                signal: SIGSEGV,
            },
            Expected::Kill => Measurement::Signal {
                exec: false,
                signal: SIGSEGV,
            },
            Expected::Errno(errno) => Measurement::Errno(errno),
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief The kernel killed during the exec.
    const KILL: Measurement = Measurement::Signal {
        exec: false,
        signal: SIGSEGV,
    };
    /// @brief The exec completed.
    const RUN: Measurement = Measurement::Exit {
        exec: true,
        status: 0,
    };
    /// @brief `execve` returned `ENOEXEC`.
    const NOEXEC: Measurement = Measurement::Errno(8);

    /// @brief A verdict of acceptance.
    ///
    /// @param interpreter Whether the file names one.
    ///
    /// @return The verdict.
    fn accepted(interpreter: bool) -> Verdict {
        Verdict::Accepted { interpreter }
    }

    /// @brief A verdict of load failure.
    ///
    /// @param interpreter Whether the file names one.
    ///
    /// @return The verdict.
    fn failure(interpreter: bool) -> Verdict {
        Verdict::LoadFailure {
            interpreter,
            reason: String::new(),
        }
    }

    /// @brief Whether the pair is a contradiction.
    ///
    /// @param verdict What the crate says.
    ///
    /// @param measured What the kernel did.
    ///
    /// @return `true` for a contradiction.
    fn contradicts(verdict: &Verdict, measured: Measurement) -> bool {
        matches!(compare(verdict, measured), Class::Contradiction(_))
    }

    /// @brief A refusal agrees only with its own errno.
    #[test]
    fn refusal_needs_the_same_errno() {
        assert_eq!(compare(&Verdict::Refusal(8), NOEXEC), Class::Refusal(8));
        assert!(contradicts(&Verdict::Refusal(22), NOEXEC));
        assert!(contradicts(&Verdict::Refusal(8), RUN));
        assert!(contradicts(&Verdict::Refusal(8), KILL));
    }

    /// @brief An errno for an accepted file counts unless it has an interpreter.
    #[test]
    fn errno_for_an_accepted_file() {
        assert!(contradicts(&accepted(false), NOEXEC));
        assert!(contradicts(&failure(false), NOEXEC));
        assert_eq!(compare(&accepted(true), NOEXEC), Class::Interpreter);
        assert_eq!(compare(&failure(true), NOEXEC), Class::Interpreter);
    }

    /// @brief A predicted load failure needs a kill during the exec.
    #[test]
    fn load_failure_needs_a_kill() {
        assert_eq!(compare(&failure(false), KILL), Class::Killed);
        assert!(contradicts(&failure(false), RUN));
        assert!(contradicts(&failure(true), RUN));
        let later = Measurement::Signal {
            exec: true,
            signal: SIGSEGV,
        };
        assert!(contradicts(&failure(false), later));
    }

    /// @brief An accepted file may do anything after the exec.
    #[test]
    fn accepted_file_that_completes_agrees() {
        let crashed = Measurement::Signal {
            exec: true,
            signal: 4,
        };
        for measured in [RUN, crashed] {
            assert_eq!(compare(&accepted(false), measured), Class::Loads);
            assert_eq!(compare(&accepted(true), measured), Class::Loads);
        }
    }

    /// @brief An accepted file killed during the exec is reported apart.
    #[test]
    fn accepted_file_that_is_killed() {
        assert_eq!(compare(&accepted(false), KILL), Class::AcceptedButKilled);
        assert_eq!(compare(&accepted(true), KILL), Class::Interpreter);
    }

    /// @brief Any other end without an exec is not explained by the rules.
    #[test]
    fn unexplained_end_is_a_contradiction() {
        let alarm = Measurement::Signal {
            exec: false,
            signal: 14,
        };
        assert!(contradicts(&accepted(false), alarm));
        assert!(contradicts(&accepted(true), alarm));
        assert!(contradicts(&failure(false), alarm));
    }

    /// @brief Predictions compare the whole outcome.
    #[test]
    fn predictions() {
        assert!(fulfills(Expected::Exit(0), RUN));
        assert!(!fulfills(Expected::Exit(7), RUN));
        assert!(fulfills(Expected::Kill, KILL));
        assert!(!fulfills(Expected::Crash, KILL));
        assert!(fulfills(Expected::Errno(8), NOEXEC));
    }

    /// @brief The crate's answer is translated into a verdict.
    #[test]
    fn verdict_of_a_non_elf_file() {
        let limits = LoadLimits::default();
        assert_eq!(verdict(b"text", &limits), Verdict::Refusal(8));
    }
}
