/*
 * @file labbook.rs
 * @brief Says of each group of the two matrices whether it is solved, not solved
 *        or out of scope.
 * @author Santiago Caicedo
 * @date 2026-12-28
 * @since 1.0.0
 * @copyright Apache-2.0
 */

//! @brief Writes the state of each group of the two matrices, from their tables.
//!
//! The results are not measured here. They come from the tables of
//! `docs/unpacking.md` and `docs/anti-emulation.md`, which `matrix` and `redpills`
//! write. A group that is not all right needs an entry in `causes.rs`, and an
//! entry whose group is all right fails, so none of them can be forgotten.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;

use crate::matrix::replace;
use crate::workspace;

mod causes;

use causes::{OUT_OF_SCOPE, PACKED};

/// @brief The document that is written.
const DOCUMENT: &str = "docs/labbook.md";

/// @brief The document with the results of `matrix`.
const UNPACKING: &str = "docs/unpacking.md";

/// @brief The document with the results of `redpills`.
const DETECTION: &str = "docs/anti-emulation.md";

/// @brief The columns that say how many samples are right. A group has as many as
/// the lowest of those that its table has.
const RIGHT: [&str; 5] = ["Right", "Entry point", "Segments", "Runs", "Confirmed"];

/// @brief How a group ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// @brief Everything in it is right.
    Solved,
    /// @brief Something is not, and it could be.
    Open,
    /// @brief Something is not, and 1.0 does not promise it.
    Out,
}

impl State {
    /// @brief The words of the table.
    ///
    /// @return The words.
    const fn name(self) -> &'static str {
        match self {
            Self::Solved => "solved",
            Self::Open => "**not solved**",
            Self::Out => "out of scope",
        }
    }
}

/// @brief A table of the results, and how its rows are joined into groups.
struct Part {
    /// @brief The heading above the table, which also names the part.
    heading: &'static str,
    /// @brief Which table below the heading, from 0.
    table: usize,
    /// @brief The columns that make a group.
    keys: &'static [&'static str],
}

/// @brief Every table of the results that counts packed programs.
const PARTS: [Part; 9] = [
    part("As UPX made them", 0, &["UPX", "Kind"]),
    part("Edited afterwards", 0, &["Edit"]),
    part("Other compilers", 0, &["Program", "Kind"]),
    part("UPX with another stub", 0, &["Change"]),
    part("Dynamic programs", 0, &["Program"]),
    part("Dynamic programs", 1, &["Edit"]),
    part("Libraries", 0, &["UPX"]),
    part("Packed by toypack", 0, &["Layers", "Decoy", "Pages"]),
    part(
        "Packed by toypack, with lies",
        0,
        &["The step that lies", "How the program starts"],
    ),
];

/// @brief Makes a part.
///
/// @param heading See [`Part::heading`].
///
/// @param table See [`Part::table`].
///
/// @param keys See [`Part::keys`].
///
/// @return The part.
const fn part(heading: &'static str, table: usize, keys: &'static [&'static str]) -> Part {
    Part {
        heading,
        table,
        keys,
    }
}

/// @brief A table of a document.
#[derive(Debug, PartialEq, Eq)]
struct Table<'a> {
    /// @brief The names of the columns.
    names: Vec<&'a str>,
    /// @brief The rows, without the one that adds up the others.
    rows: Vec<Vec<&'a str>>,
}

impl<'a> Table<'a> {
    /// @brief Finds a table.
    ///
    /// @param text The document.
    ///
    /// @param heading The heading above it.
    ///
    /// @param index Which one below that heading, from 0.
    ///
    /// @return The table.
    ///
    /// @retval `Err(String)` It is not there.
    fn find(text: &'a str, heading: &str, index: usize) -> Result<Self, String> {
        let missing = || format!("there is no table {index} below the heading {heading}");
        let below = text
            .lines()
            .skip_while(|line| line.trim_start_matches('#').trim() != heading)
            .skip(1)
            .take_while(|line| !line.starts_with('#'));
        let mut tables: Vec<Vec<&str>> = Vec::new();
        let mut inside = false;
        for line in below {
            let row = line.starts_with('|');
            if row && !inside {
                tables.push(Vec::new());
            }
            inside = row;
            if row && let Some(table) = tables.last_mut() {
                table.push(line);
            }
        }
        let lines = tables.get(index).ok_or_else(missing)?;
        let mut rows = lines.iter().map(|line| {
            let cells = line.trim().trim_matches('|').split('|');
            cells.map(str::trim).collect::<Vec<_>>()
        });
        let names = rows.next().ok_or_else(missing)?;
        // The line of hyphens is not a row.
        let rows: Vec<_> = rows.skip(1).filter(|row| row[0] != "All").collect();
        if rows.is_empty() || rows.iter().any(|row| row.len() != names.len()) {
            return Err(format!(
                "the table below {heading} has no rows, or odd ones"
            ));
        }
        Ok(Self { names, rows })
    }

    /// @brief Finds a column.
    ///
    /// @param name Its name.
    ///
    /// @return Its place.
    ///
    /// @retval `Err(String)` There is no such column.
    fn column(&self, name: &str) -> Result<usize, String> {
        let place = self.names.iter().position(|it| *it == name);
        place.ok_or_else(|| format!("no column {name} in {:?}", self.names))
    }
}

/// @brief Reads a number of a table.
///
/// @param text The cell.
///
/// @return The number.
///
/// @retval `Err(String)` It is something else.
fn number(text: &str) -> Result<usize, String> {
    text.parse().map_err(|error| format!("{text}: {error}"))
}

/// @brief Counts how many groups end in each way.
#[derive(Debug, Default, PartialEq, Eq)]
struct Tally([usize; 3]);

impl Tally {
    /// @brief Counts one more.
    ///
    /// @param state How it ends.
    fn add(&mut self, state: State) {
        self.0[state as usize] += 1;
    }

    /// @brief Writes the counts.
    ///
    /// @return A piece of a sentence.
    fn text(&self) -> String {
        let [solved, open, out] = self.0;
        format!("{solved} are solved, {open} are not, and {out} are out of scope")
    }
}

/// @brief Writes the table of a part.
///
/// @param text The document with the results.
///
/// @param part The part.
///
/// @param\[in,out\] tally Counts the groups.
///
/// @param\[in,out\] used Receives the places of the causes that were needed.
///
/// @return The table.
///
/// @retval `Err(String)` The table is not as expected, or a group that is not
/// all right has no cause.
fn packed(
    text: &str,
    part: &Part,
    tally: &mut Tally,
    used: &mut Vec<usize>,
) -> Result<String, String> {
    let table = Table::find(text, part.heading, part.table)?;
    let keys: Vec<usize> = part
        .keys
        .iter()
        .map(|name| table.column(name))
        .collect::<Result<_, _>>()?;
    let samples = table.column("Samples")?;
    let right: Vec<usize> = RIGHT
        .iter()
        .filter_map(|name| table.column(name).ok())
        .collect();
    let mut groups: BTreeMap<Vec<&str>, [usize; 2]> = BTreeMap::new();
    let mut order = Vec::new();
    for row in &table.rows {
        let key: Vec<&str> = keys.iter().map(|&column| row[column]).collect();
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        let counts = groups.entry(key).or_default();
        counts[0] += number(row[samples])?;
        let mut least = usize::MAX;
        for &column in &right {
            least = least.min(number(row[column])?);
        }
        counts[1] += least;
    }

    let mut out = format!(
        "| {} | Samples | Right | State | Cause |\n|{} ---: | ---: | --- | --- |\n",
        part.keys.join(" | "),
        " --- |".repeat(part.keys.len())
    );
    for key in order {
        let [all, right] = groups[&key];
        let (state, cause) = if right == all {
            (State::Solved, "")
        } else {
            let place = PACKED
                .iter()
                .position(|it| it.0 == part.heading && it.1 == key.as_slice());
            let place = place.ok_or_else(|| {
                format!(
                    "{}: {key:?} is not all right and has no cause",
                    part.heading
                )
            })?;
            used.push(place);
            (State::Open, PACKED[place].2)
        };
        tally.add(state);
        let _ = writeln!(
            out,
            "| {} | {all} | {right} | {} | {cause} |",
            key.join(" | "),
            state.name()
        );
    }
    Ok(out)
}

/// @brief Writes the table of the techniques that find the emulator.
///
/// @param text The document with the results.
///
/// @param\[in,out\] tally Counts the techniques.
///
/// @return The table.
///
/// @retval `Err(String)` The tables are not as expected, or a technique is
/// recorded as out of scope and does not find the emulator.
fn techniques(text: &str, tally: &mut Tally) -> Result<String, String> {
    let table = Table::find(text, "The results", 0)?;
    let costs = Table::find(text, "What closing each gap would cost", 0)?;
    let columns = ["Program", "Technique", "Emulator", "Result"];
    let [program, technique, emulator, result] = columns.map(|name| table.column(name));
    let (program, technique, emulator, result) = (program?, technique?, emulator?, result?);
    let mut out = String::from(
        "| Program | Technique | In the emulator | State | What it would take |\n\
         | --- | --- | --- | --- | --- |\n",
    );
    let mut left: Vec<&str> = OUT_OF_SCOPE.to_vec();
    for row in &table.rows {
        // The name is a link to the source: [`name`](path).
        let name = row[program].split('`').nth(1).unwrap_or_default();
        let (state, cost) = if row[result] == "not detected" {
            (State::Solved, "")
        } else {
            let known = left.iter().position(|it| *it == name);
            let state = known.map_or(State::Open, |place| {
                left.remove(place);
                State::Out
            });
            let cost = costs
                .rows
                .iter()
                .find(|row| row[0].trim_matches('`') == name);
            (state, cost.ok_or_else(|| format!("{name} has no cost"))?[1])
        };
        tally.add(state);
        let _ = writeln!(
            out,
            "| `{name}` | {} | {} | {} | {cost} |",
            row[technique],
            row[emulator],
            state.name()
        );
    }
    if left.is_empty() {
        Ok(out)
    } else {
        Err(format!("out of scope, and not a gap: {}", left.join(", ")))
    }
}

/// @brief Writes the generated part of the document.
///
/// @param unpacking The text of `docs/unpacking.md`.
///
/// @param detection The text of `docs/anti-emulation.md`.
///
/// @return The text, in Markdown.
///
/// @retval `Err(String)` See [`packed`] and [`techniques`], or a cause is of a
/// group that is all right.
fn document(unpacking: &str, detection: &str) -> Result<String, String> {
    let (mut groups, mut used) = (Tally::default(), Vec::new());
    let mut body = String::new();
    let mut last = "";
    for part in &PARTS {
        if part.heading != last {
            let _ = writeln!(body, "### {}\n", part.heading);
            last = part.heading;
        }
        let table = packed(unpacking, part, &mut groups, &mut used)?;
        let _ = writeln!(body, "{table}");
    }
    for (place, (heading, key, _)) in PACKED.iter().enumerate() {
        if !used.contains(&place) {
            return Err(format!("{heading}: {key:?} has a cause and needs none"));
        }
    }
    let mut found = Tally::default();
    let techniques = techniques(detection, &mut found)?;
    Ok(format!(
        "Of the {} groups of packed programs, {}. Of the {} techniques, {}.\n\n\
         {body}### Techniques that look for the emulator\n\n{techniques}",
        groups.0.iter().sum::<usize>(),
        groups.text(),
        found.0.iter().sum::<usize>(),
        found.text(),
    ))
}

/// @brief Runs `cargo xtask labbook`.
///
/// @param args Nothing, to compare, or `--write-doc`.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, a file cannot be read or
/// written, a group has no cause, or the document says something else than the
/// tables that it comes from.
pub fn run(args: &[String]) -> Result<(), String> {
    let write = match args {
        [] => false,
        [option] if option == "--write-doc" => true,
        _ => return Err("labbook takes --write-doc and nothing else".to_owned()),
    };
    let root = workspace::root()?;
    let read = |path: &str| {
        let text = fs::read_to_string(root.join(path));
        // Git can change the line breaks when it checks a file out.
        text.map(|text| text.replace("\r\n", "\n"))
            .map_err(|error| format!("{path}: {error}"))
    };
    let old = read(DOCUMENT)?;
    let new = replace(
        "labbook",
        &old,
        &document(&read(UNPACKING)?, &read(DETECTION)?)?,
    )?;
    if write {
        fs::write(root.join(DOCUMENT), new).map_err(|error| format!("{DOCUMENT}: {error}"))?;
        println!("labbook: wrote {DOCUMENT}");
    } else if new == old {
        println!("labbook: {DOCUMENT} is up to date");
    } else {
        return Err(format!(
            "{DOCUMENT} is out of date, run `cargo xtask labbook --write-doc`"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief A document with one table.
    fn with(heading: &str, table: &str) -> String {
        format!("# x\n\n### {heading}\n\ntext\n\n{table}\n### Other\n\n| A |\n| --- |\n| 1 |\n")
    }

    #[test]
    fn rows_are_joined_and_judged() {
        let text = with(
            "Edited afterwards",
            "| Edit | UPX | Samples | Entry point | Segments | Runs |\n\
             | --- | --- | ---: | ---: | ---: | ---: |\n\
             | a | 1 | 2 | 2 | 2 | 2 |\n| a | 2 | 3 | 3 | 3 | 3 |\n| All | | 5 | 5 | 5 | 5 |\n",
        );
        let (mut tally, mut used) = (Tally::default(), Vec::new());
        let table = packed(&text, &PARTS[1], &mut tally, &mut used).expect("it is right");
        assert!(table.ends_with("| a | 5 | 5 | solved |  |\n"), "{table}");
        assert_eq!((tally, used), (Tally([1, 0, 0]), Vec::new()));

        // One that does not run has no cause.
        let text = text.replace("| 3 | 3 | 3 | 3 |", "| 3 | 3 | 3 | 2 |");
        let error = packed(&text, &PARTS[1], &mut Tally::default(), &mut Vec::new());
        assert!(error.expect_err("it has no cause").contains("no cause"));
    }

    #[test]
    fn a_table_that_is_not_there_is_an_error() {
        let text = with("Here", "| A | B |\n| --- | --- |\n| 1 | 2 |\n");
        let table = Table::find(&text, "Here", 0).expect("it is there");
        assert_eq!(table.rows, [["1", "2"]]);
        assert!(table.column("C").is_err());
        assert!(Table::find(&text, "Here", 1).is_err());
        assert!(Table::find(&text, "There", 0).is_err());
    }

    #[test]
    fn every_gap_of_the_documents_has_its_state() {
        // The documents of the repository, which are the only real case.
        let unpacking = include_str!("../../docs/unpacking.md");
        let detection = include_str!("../../docs/anti-emulation.md");
        document(unpacking, detection).expect("every gap has a cause");
        // A gap that was closed cannot stay in the list.
        let closed = detection.replace("| **stops** |", "| not detected |");
        assert!(document(unpacking, &closed).is_err());
    }
}
