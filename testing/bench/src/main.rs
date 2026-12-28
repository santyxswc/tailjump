/*
 * @file main.rs
 * @brief Measures how fast the emulator and the unpacker execute fixed programs.
 * @details Run it with `cargo xtask bench`, which compiles it as what is
 *          released. docs/performance.md explains the numbers.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 0.7.0
 * @copyright Apache-2.0
 */

//! @brief Measures how fast the emulator and the unpacker execute fixed programs.

mod loads;
mod measure;
mod program;
mod report;
#[cfg(feature = "unicorn")]
mod rival;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use loads::Load;
use measure::{Speed, Way, processor_time, rate};
use report::{Report, Row};

/// @brief What the arguments ask for.
#[derive(Debug, PartialEq, Eq)]
struct Options {
    /// @brief How many times each thing is measured.
    rounds: usize,
    /// @brief Directory of the samples.
    samples: PathBuf,
    /// @brief The only program to measure.
    only: Option<String>,
    /// @brief Where to write the results as JSON.
    json: Option<PathBuf>,
    /// @brief Results of the same computer to compare with.
    compare: Option<PathBuf>,
    /// @brief Whether the counts have to be the recorded ones.
    check: bool,
    /// @brief Directory for the programs, if they are only written.
    save: Option<PathBuf>,
}

/// @brief Reads the arguments.
///
/// @param args The arguments.
///
/// @return What they ask for.
///
/// @retval `Err(_)` One is not known, or lacks its value.
fn options(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        rounds: 11,
        samples: "samples/out".into(),
        only: None,
        json: None,
        compare: None,
        check: false,
        save: None,
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--rounds" => {
                let rounds = value()?.parse().ok().filter(|rounds| *rounds > 0);
                options.rounds = rounds.ok_or("--rounds needs a number above zero")?;
            }
            "--samples" => options.samples = value()?.into(),
            "--only" => options.only = Some(value()?),
            "--json" => options.json = Some(value()?.into()),
            "--compare" => options.compare = Some(value()?.into()),
            "--check" => options.check = true,
            "--save" => options.save = Some(value()?.into()),
            _ => return Err(format!("bench does not take {arg}")),
        }
    }
    Ok(options)
}

/// @brief Reads the name of the processor.
///
/// @return The name, or a sentence that says that there is none.
fn processor() -> String {
    let text = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    text.lines()
        .find_map(|line| line.strip_prefix("model name")?.split_once(": "))
        .map_or("one that does not say its name", |(_, name)| name)
        .to_owned()
}

/// @brief Something that is measured with a program.
struct Contest<'a> {
    /// @brief Name for the tables.
    name: String,
    /// @brief The way, if it is ours.
    way: Option<Way>,
    /// @brief Measures it once.
    measure: Box<dyn Fn() -> Result<f64, String> + 'a>,
    /// @brief The measurements.
    values: Vec<f64>,
}

/// @brief Prepares our ways of executing a program.
///
/// @param load The program.
///
/// @param instructions How many it executes.
///
/// @return One for each way.
fn ours(load: &Load, instructions: u64) -> Vec<Contest<'_>> {
    let ours = Way::ALL.into_iter().map(|way| Contest {
        name: way.name().to_owned(),
        way: Some(way),
        measure: Box::new(move || {
            let before = processor_time()?;
            let executed = way.execute(&load.file)?;
            let after = processor_time()?;
            if executed != instructions {
                return Err(format!("{executed} instructions and not {instructions}"));
            }
            Ok(rate(executed, after.saturating_sub(before)))
        }),
        values: Vec::new(),
    });
    ours.collect()
}

/// @brief Prepares the ways of Unicorn.
///
/// @param load The program.
///
/// @param instructions How many it executes.
///
/// @return One for each way.
///
/// @retval `Err(_)` The program cannot be written down for it.
#[cfg(feature = "unicorn")]
fn theirs(load: &Load, instructions: u64) -> Result<Vec<Contest<'static>>, String> {
    let script = std::rc::Rc::new(rival::script(&load.file)?);
    let theirs = rival::WAYS.map(|(name, watched)| {
        let script = std::rc::Rc::clone(&script);
        Contest {
            name: name.to_owned(),
            way: None,
            measure: Box::new(move || rival::measure(&script, watched, instructions)),
            values: Vec::new(),
        }
    });
    Ok(theirs.into())
}

/// @brief Measures every program.
///
/// Each round measures everything once, so that what the computer does for a
/// while does not fall on one program only.
///
/// @param loads The programs.
///
/// @param rounds How many rounds.
///
/// @return The report.
///
/// @retval `Err(_)` A program did not run as expected.
fn measure_all(loads: &[Load], rounds: usize) -> Result<Report, String> {
    let mut all = Vec::new();
    for load in loads {
        let explain = |error| format!("{}: {error}", load.name);
        let counts = program::count(&load.file).map_err(explain)?;
        #[cfg_attr(
            not(feature = "unicorn"),
            expect(unused_mut, reason = "Unicorn adds more")
        )]
        let mut contests = ours(load, counts.instructions);
        #[cfg(feature = "unicorn")]
        contests.extend(theirs(load, counts.instructions).map_err(explain)?);
        all.push((load, counts, contests));
    }
    for _ in 0..rounds {
        for (load, _, contests) in &mut all {
            for contest in contests {
                let value = (contest.measure)();
                let value =
                    value.map_err(|error| format!("{}: {}: {error}", load.name, contest.name))?;
                contest.values.push(value);
            }
        }
    }
    let rows = all.into_iter().map(|(load, counts, contests)| {
        let mut row = Row {
            load: load.name.to_owned(),
            about: load.about.to_owned(),
            counts,
            speeds: Vec::new(),
            others: Vec::new(),
        };
        for contest in contests {
            let Some(speed) = Speed::of(contest.values) else {
                continue;
            };
            match contest.way {
                Some(way) => row.speeds.push((way, speed)),
                None => row.others.push((contest.name, speed)),
            }
        }
        row
    });
    Ok(Report {
        schema: Report::SCHEMA.to_owned(),
        processor: processor(),
        rounds,
        rows: rows.collect(),
    })
}

/// @brief Writes the programs as files, for whoever measures processes.
///
/// @param loads The programs.
///
/// @param directory Where they go. Each file has the name of its program.
///
/// @return Nothing.
///
/// @retval `Err(_)` One cannot be written.
fn save(loads: &[Load], directory: &Path) -> Result<(), String> {
    for load in loads {
        let path = directory.join(load.name);
        fs::write(&path, &load.file).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

/// @brief Does what the arguments ask for.
///
/// @return Nothing.
///
/// @retval `Err(_)` Something could not be measured, or costs more work than
/// what is recorded.
fn work() -> Result<(), String> {
    let options = options(std::env::args().skip(1))?;
    let mut loads = loads::all(&options.samples)?;
    if let Some(only) = &options.only {
        loads.retain(|load| load.name == only);
        if loads.is_empty() {
            return Err(format!("there is no program {only}"));
        }
    }
    if let Some(directory) = &options.save {
        return save(&loads, directory);
    }
    let report = measure_all(&loads, options.rounds)?;
    println!("{}", report.text());
    if let Some(path) = &options.json {
        let text = serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?;
        fs::write(path, text + "\n").map_err(|error| format!("{}: {error}", path.display()))?;
    }
    if let Some(path) = &options.compare {
        let explain = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
        let text = fs::read_to_string(path).map_err(|error| explain(&error))?;
        let before: Report = serde_json::from_str(&text).map_err(|error| explain(&error))?;
        // Time only warns: the computer may have been busy.
        for line in report.slower_than(&before) {
            println!("SLOWER {line}");
        }
    }
    if options.check {
        report.check()?;
    }
    Ok(())
}

/// @brief Runs the measurements.
///
/// @return 0, or 1 if something went wrong.
fn main() -> ExitCode {
    match work() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("bench: {message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{measure_all, options, save};
    use crate::loads::{Load, program};

    #[test]
    fn arguments_are_read() {
        let read = |list: &[&str]| options(list.iter().map(ToString::to_string));
        let all = read(&["--rounds", "3", "--only", "loop", "--check", "--json", "x"]);
        let all = all.expect("they are valid");
        assert_eq!((all.rounds, all.check), (3, true));
        assert_eq!(all.only.as_deref(), Some("loop"));
        assert!(read(&["--rounds", "0"]).is_err());
        assert!(read(&["--json"]).is_err());
        assert!(read(&["x"]).is_err());
    }

    #[test]
    fn a_program_is_measured_in_every_way() {
        let load = |code: &[u8]| Load {
            name: "small",
            about: "a program for the test",
            file: program(code),
        };
        // mov eax, 60; xor edi, edi; syscall
        let small = load(&[0xb8, 60, 0, 0, 0, 0x31, 0xff, 0x0f, 0x05]);
        let report = measure_all(&[small], 3).expect("it ends by itself");
        let row = &report.rows[0];
        assert_eq!((report.rounds, row.counts.instructions), (3, 3));
        assert_eq!(row.speeds.len(), 2);
        let missing = std::path::Path::new("/nowhere/at/all");
        assert!(save(&[load(&[0xf4])], missing).is_err());
        // ud2 is not an end of its own.
        assert!(measure_all(&[load(&[0x0f, 0x0b])], 1).is_err());
    }
}
