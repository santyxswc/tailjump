/*
 * @file campaign.rs
 * @brief Compares the reference processors with each other over generated cases.
 * @details `cargo xtask difftest` runs it.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Compares the reference processors with each other over generated
//! cases.
//!
//! It is an example because examples can use the crates of the references,
//! which depend on this one. To compare another processor, add it to
//! [`SOURCES`].

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use difftest::campaign::{Plan, Processors, Report, run};
use difftest::{Processor, contract, fidelity, operations, sequence};

/// @brief Name of a processor, and the function that creates it.
type Source = (&'static str, fn() -> Result<Box<dyn Processor>, String>);

/// @brief The processors that can take part.
const SOURCES: [Source; 3] = [
    (oracle_native::NAME, oracle_native::create),
    (oracle_unicorn::NAME, oracle_unicorn::create),
    (emulated::NAME, emulated::create),
];

/// @brief Text printed when the command line is not understood.
const USAGE: &str = "usage: cargo xtask difftest [options]

  --cases N           cases of each instruction, 300 without it
  --least N           go on until each encoding has N cases that both processors
                      answer, and fail if one does not get there
  --seed S            the same seed gives the same cases
  --sequences N       sequences of up to 16 instructions, 1000 without it
  --only NAME         one instruction, such as add or jcc, or sequence for only
                      the sequences
  --index I           only the case number I
  --reference WHICH   what the emulator is compared with: native, unicorn or
                      both. Without it, those that this machine has, with a
                      notice about the others
  --jobs N            threads, one for each processor of the machine without it
  --save DIR          write each failure to DIR, to be kept as a regression case
  --write-doc         write the tables of docs/fidelity.md and stop
  --record            write the results to docs/fidelity.md if all is explained";

/// @brief Cases of each instruction without `--cases`.
const DEFAULT_CASES: u32 = 300;
/// @brief Sequences without `--sequences`.
const DEFAULT_SEQUENCES: u32 = 1000;
/// @brief Seed without `--seed`.
const DEFAULT_SEED: u64 = 20_261_227;
/// @brief The document with the tables, from the root of the repository.
const DOCUMENT: &str = "docs/fidelity.md";

/// @brief The command line.
#[derive(Debug)]
struct Options {
    /// @brief What to run.
    plan: Plan,
    /// @brief How many sequences.
    sequences: u32,
    /// @brief Which processors. `None` for those that are available.
    reference: Option<String>,
    /// @brief Directory that receives the failures.
    save: Option<PathBuf>,
    /// @brief Whether to write the document instead.
    write_doc: bool,
    /// @brief Whether to write the results to the document.
    record: bool,
}

/// @brief Parses the command line.
///
/// @param args The arguments.
///
/// @return The options.
///
/// @retval `Err` An option is unknown, or its value is missing or wrong.
fn options(args: &[String]) -> Result<Options, String> {
    let mut options = Options {
        plan: Plan {
            operations: operations(),
            first: 0,
            cases: DEFAULT_CASES,
            least: 0,
            seed: DEFAULT_SEED,
            jobs: std::thread::available_parallelism().map_or(1, usize::from),
        },
        sequences: DEFAULT_SEQUENCES,
        reference: None,
        save: None,
        write_doc: false,
        record: false,
    };
    let mut args = args.iter();
    while let Some(name) = args.next() {
        let mut value = || args.next().ok_or(format!("{name} needs a value"));
        let wrong = |error| format!("{name}: {error}");
        match name.as_str() {
            "--cases" => options.plan.cases = value()?.parse().map_err(wrong)?,
            "--least" => options.plan.least = value()?.parse().map_err(wrong)?,
            "--seed" => options.plan.seed = value()?.parse().map_err(wrong)?,
            "--jobs" => options.plan.jobs = value()?.parse().map_err(wrong)?,
            "--sequences" => options.sequences = value()?.parse().map_err(wrong)?,
            "--index" => {
                options.plan.first = value()?.parse().map_err(wrong)?;
                options.plan.cases = 1;
                options.plan.least = 0;
                options.sequences = options.sequences.min(1);
            }
            "--only" => {
                let only = value()?;
                options.plan.operations.retain(|name| name == only);
                if only == sequence::NAME {
                    continue;
                }
                options.sequences = 0;
                if options.plan.operations.is_empty() {
                    let names = operations().join(" ");
                    return Err(format!("--only {only}: it is not one of {names} sequence"));
                }
            }
            "--reference" => {
                let which = value()?;
                if !["native", "unicorn", "both"].contains(&which.as_str()) {
                    return Err(format!("--reference {which}: native, unicorn or both"));
                }
                options.reference = Some(which.clone());
            }
            "--save" => options.save = Some(PathBuf::from(value()?)),
            "--write-doc" => options.write_doc = true,
            "--record" => options.record = true,
            other => return Err(format!("unknown option {other}\n\n{USAGE}")),
        }
    }
    Ok(options)
}

/// @brief Chooses the processors and checks each one with the contract battery.
///
/// @param reference What the user asked for.
///
/// @return The functions that create them.
///
/// @retval `Err` One that was asked for is not available, there is none, or one
/// does not pass the battery.
fn select(reference: Option<&str>) -> Result<Vec<Source>, String> {
    let mut selected = Vec::new();
    for (name, create) in SOURCES {
        let excluded = reference.is_some_and(|which| which != "both" && which != name);
        if excluded && name != emulated::NAME {
            continue;
        }
        let mut processor = match create() {
            Ok(processor) => processor,
            Err(message) if reference.is_none() => {
                println!("NOTICE: {name} takes no part. {message}");
                continue;
            }
            Err(message) => return Err(format!("{name}: {message}")),
        };
        let passed = contract::check(processor.as_mut())
            .map_err(|wrong| format!("{name} fails the battery:\n{}", wrong.join("\n")))?;
        println!(
            "{name}: {}. {} contract cases passed",
            processor.model(),
            passed.cases
        );
        for case in passed.unsupported {
            println!("{name} does not support a contract case: {case}");
        }
        selected.push((name, create));
    }
    if selected.is_empty() {
        return Err("no processor is available".to_owned());
    }
    if selected.len() == 1 {
        println!("NOTICE: without a reference there is nothing to compare the emulator with");
    }
    Ok(selected)
}

/// @brief Writes each failure to a file.
///
/// @param directory Directory for the files. It is created.
///
/// @param report The report with the failures.
///
/// @return Nothing.
///
/// @retval `Err` A file cannot be written.
fn save(directory: &Path, report: &Report) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{}: {error}", directory.display());
    std::fs::create_dir_all(directory).map_err(failed)?;
    for failure in &report.failures {
        let comment: Vec<String> = failure.lines.iter().map(|l| format!("# {l}\n")).collect();
        let text = comment.concat() + &failure.case.to_string();
        let name = format!("{}-{}.case", failure.operation, failure.index);
        std::fs::write(directory.join(name), text).map_err(failed)?;
    }
    Ok(())
}

/// @brief Does what the command line asks for.
///
/// @param args The arguments.
///
/// @return Nothing.
///
/// @retval `Err` The campaign failed or could not run.
fn main_with(args: &[String]) -> Result<(), String> {
    let options = options(args)?;
    if options.write_doc {
        return write_document(fidelity::update);
    }
    let sources = select(options.reference.as_deref())?;
    let plan = &options.plan;
    println!("seed {}, {} threads\n", plan.seed, plan.jobs);
    let create =
        || -> Result<Processors, String> { sources.iter().map(|(_, create)| create()).collect() };
    let mut reports = Vec::new();
    let mut finish = |start: std::time::Instant, report: Report| {
        println!("{report}");
        println!("{:.1} s\n", start.elapsed().as_secs_f64());
        if let Some(directory) = &options.save {
            save(directory, &report)?;
        }
        reports.push(report);
        Ok::<(), String>(())
    };
    if !plan.operations.is_empty() {
        let start = std::time::Instant::now();
        finish(start, run(plan, &create)?)?;
    }
    if options.sequences > 0 {
        let plan = sequence::Plan {
            first: plan.first,
            count: options.sequences,
            seed: plan.seed,
            jobs: plan.jobs,
        };
        let start = std::time::Instant::now();
        finish(start, sequence::run(&plan, &create)?)?;
    }
    if let Some(report) = reports.first().filter(|_| !plan.operations.is_empty()) {
        let lacking = report.short_of(plan);
        for encoding in &lacking {
            println!("TOO FEW {encoding}");
        }
        if !lacking.is_empty() {
            return Err(format!("not every encoding has {} cases", plan.least));
        }
    }
    if !reports.iter().all(Report::passed) {
        return Err("there are differences that nothing explains, see above".to_owned());
    }
    if options.record {
        let [cases, sequences] = &reports[..] else {
            return Err("--record needs the instructions and the sequences".to_owned());
        };
        let model = sources[0].1()?.model();
        let machine = format!("On {model}, with the seed {}:", plan.seed);
        return write_document(|text| fidelity::record(text, &machine, cases, sequences));
    }
    Ok(())
}

/// @brief Changes the document.
///
/// @param change Receives the text and returns the new one.
///
/// @return Nothing.
///
/// @retval `Err` The document cannot be read, changed or written.
fn write_document(change: impl Fn(&str) -> Result<String, String>) -> Result<(), String> {
    let failed = |error: std::io::Error| format!("{DOCUMENT}: {error}");
    let document = std::fs::read_to_string(DOCUMENT).map_err(failed)?;
    std::fs::write(DOCUMENT, change(&document)?).map_err(failed)
}

/// @brief Runs the campaign.
///
/// @return 0 if every difference is explained, and 1 otherwise.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match main_with(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("difftest: {message}");
            ExitCode::FAILURE
        }
    }
}
