/*
 * @file main.rs
 * @brief Entry point of the development tasks: dispatches to a subcommand.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Development tasks of the workspace, run as `cargo xtask <subcommand>`.

mod bench;
mod difftest;
mod doc_style;
mod kernel_diff;
mod labbook;
mod layers;
mod links;
mod load_diff;
mod matrix;
mod mutants;
mod processes;
mod redpills;
mod samples;
mod support;
mod syscall_diff;
mod workspace;

use std::process::ExitCode;

/// @brief Text printed when no known subcommand is given.
const USAGE: &str = "usage: cargo xtask <subcommand> [arguments]

  layers
      check the dependency rule between the crates
  doc-style
      check the file headers and the documentation tags
  links
      check that the links between the documents lead somewhere, without network
  labbook [--write-doc]
      compare docs/labbook.md with the tables of docs/unpacking.md and
      docs/anti-emulation.md, or write it from them
  kernel-diff [--mutants N] [--seed S] [--keep DIR]
      compare the verdicts of tailjump-elf with the running kernel
  load-diff [--mutants N] [--seed S] [--programs DIR] [--keep DIR] [--exact]
      compare the memory that tailjump-linux makes with that of the running
      kernel; --exact fails if address randomization could not be disabled
  support [--check]
      write docs/support from the code; --check only compares
  difftest [--cases N] [--sequences N] [--seed S] [--only NAME] [--index I] [--jobs N]
           [--reference native|unicorn|both] [--save DIR] [--write-doc]
      compare the processor of this machine with Unicorn, one instruction at a
      time
  syscall-diff [DIR]
      run the static samples of DIR, samples/out by default, on the running
      kernel and in the emulator, and compare them to their end
  matrix [--samples DIR] [--write-doc]
      unpack every packed sample of DIR, samples/out by default, and compare the
      result with the original; do the same with what the packer of
      testing/toypack makes. Fails if it is worse than what is recorded
  compare [--prepare] [--samples DIR] [--write-doc]
      judge what samples/compare/tools.py left, the files that tailjump and
      other tools made from every packed sample, with the same rules for all of
      them. Fails if tailjump is worse than in samples/compare/recorded.tsv, and
      warns if another tool is different. --prepare writes what that script
      needs. samples/compare/run.sh does everything
  redpills [--write-doc]
      run the programs of samples/redpills on this processor and in the emulator,
      and fail if one of them finds out something else than what is recorded
  bench [--rounds N] [--samples DIR] [--only NAME] [--cpu N] [--unicorn]
        [--json FILE] [--compare FILE] [--check] [--write-doc]
      measure how many instructions per second `run` and `unpack` execute, with
      the same four programs; --cpu stays on one processor, --unicorn measures
      Unicorn too, --compare tells what is slower than in the FILE of another
      run, and --check fails if a program costs more work than what is recorded
  bench --rivals [--cpu N] [--write-doc]
      measure whole processes instead: tailjump, QEMU and blink with the same
      programs. The other two are in the image compare, and have to be copied to
      samples/out/rivals before (docs/performance.md)
  mutants OUTPUTS DIR
      judge what xtask/mutants/run.sh left in DIR, in so many outputs, and fail
      if a change survived that is not in xtask/mutants/survivors.txt";

/// @brief A subcommand: takes the arguments after its name.
type Subcommand = fn(&[String]) -> Result<(), String>;

/// @brief Looks a subcommand up.
///
/// @param name First argument of the command line.
///
/// @return Its function, or `None` if there is no such subcommand.
fn subcommand(name: &str) -> Option<Subcommand> {
    match name {
        "layers" => Some(layers::run),
        "doc-style" => Some(doc_style::run),
        "links" => Some(links::run),
        "labbook" => Some(labbook::run),
        "kernel-diff" => Some(kernel_diff::run),
        "load-diff" => Some(load_diff::run),
        "support" => Some(support::run),
        "difftest" => Some(difftest::run),
        "syscall-diff" => Some(syscall_diff::run),
        "matrix" => Some(matrix::run),
        "compare" => Some(matrix::rivals::run),
        "redpills" => Some(redpills::run),
        "bench" => Some(bench::run),
        "mutants" => Some(mutants::run),
        _ => None,
    }
}

/// @brief Runs the subcommand named by the first argument.
///
/// @return 0 on success, 1 if the subcommand failed and 2 if it is unknown or
/// missing.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((run, rest)) = args
        .split_first()
        .and_then(|(name, rest)| Some((subcommand(name)?, rest)))
    else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(rest) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}
