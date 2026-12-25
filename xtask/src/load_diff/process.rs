/*
 * @file process.rs
 * @brief Reads the memory map, the memory and the recorded addresses of a
 *        stopped process.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Reads what `/proc/<pid>` says about a stopped process.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use crate::kernel_diff::runner::Held;

/// @brief `AT_PHDR`.
const AT_PHDR: u64 = 3;
/// @brief `AT_BASE`.
const AT_BASE: u64 = 7;
/// @brief `AT_ENTRY`.
const AT_ENTRY: u64 = 9;

/// @brief One line of `/proc/<pid>/maps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    /// @brief First address.
    pub start: u64,
    /// @brief First address after it.
    pub end: u64,
    /// @brief The four letters of the permissions.
    pub flags: String,
    /// @brief Offset in the file.
    pub offset: u64,
    /// @brief Path of the file, a name in brackets, or nothing.
    pub name: String,
}

/// @brief Parses `/proc/<pid>/maps`.
///
/// @param text Contents of the file.
///
/// @return The areas in the order of their addresses.
///
/// @retval `Err` A line does not have the known form.
pub fn parse_maps(text: &str) -> Result<Vec<Area>, String> {
    let area = |line: &str| {
        // The path is the last field and can have spaces.
        let mut fields = line.splitn(6, ' ');
        let (start, end) = fields.next()?.split_once('-')?;
        let flags = fields.next().filter(|flags| flags.len() == 4)?.to_owned();
        let offset = fields.next()?;
        fields.next()?; // device
        fields.next()?; // inode
        let hex = |digits| u64::from_str_radix(digits, 16).ok();
        Some(Area {
            start: hex(start)?,
            end: hex(end)?,
            flags,
            offset: hex(offset)?,
            name: fields.next().unwrap_or_default().trim_start().to_owned(),
        })
    };
    text.lines()
        .map(|line| area(line).ok_or(format!("unexpected line in maps: {line:?}")))
        .collect()
}

/// @brief The addresses that the kernel records in `mm_struct`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    /// @brief `start_code`.
    pub start_code: u64,
    /// @brief `end_code`.
    pub end_code: u64,
    /// @brief `start_stack`, where the kernel wrote the arguments of the
    /// program.
    pub start_stack: u64,
    /// @brief `start_data`.
    pub start_data: u64,
    /// @brief `end_data`.
    pub end_data: u64,
    /// @brief `start_brk`.
    pub start_brk: u64,
}

/// @brief Parses `/proc/<pid>/stat`.
///
/// @param text Contents of the file.
///
/// @return The addresses.
///
/// @retval `None` A field is missing or is not a number.
fn parse_stat(text: &str) -> Option<Recorded> {
    // The name of the program is between parentheses and can have anything.
    // Field 3 of proc_pid_stat(5) is the first one after it.
    let (_, rest) = text.rsplit_once(") ")?;
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let field = |number: usize| fields.get(number.checked_sub(3)?)?.parse().ok();
    Some(Recorded {
        start_code: field(26)?,
        end_code: field(27)?,
        start_stack: field(28)?,
        start_data: field(45)?,
        end_data: field(46)?,
        start_brk: field(47)?,
    })
}

/// @brief Looks a value up in the auxiliary vector.
///
/// @param vector Contents of `/proc/<pid>/auxv`.
///
/// @param key Type of the entry.
///
/// @return The value.
fn auxiliary(vector: &[u8], key: u64) -> Option<u64> {
    let (words, _) = vector.as_chunks::<8>();
    let (pairs, _) = words.as_chunks::<2>();
    pairs
        .iter()
        .map(|[key, value]| (u64::from_le_bytes(*key), u64::from_le_bytes(*value)))
        .find(|(found, _)| *found == key)
        .map(|(_, value)| value)
}

/// @brief A stopped process and what was read about it.
pub struct Process {
    /// @brief Its directory in `/proc`.
    directory: PathBuf,
    /// @brief Its memory.
    memory: File,
    /// @brief Its memory map.
    pub areas: Vec<Area>,
    /// @brief Address of the first instruction.
    pub rip: u64,
    /// @brief `AT_PHDR`.
    pub program_headers: u64,
    /// @brief `AT_BASE`.
    pub interpreter_base: u64,
    /// @brief `AT_ENTRY`.
    pub entry: u64,
    /// @brief The addresses of `mm_struct`.
    pub recorded: Recorded,
}

impl Process {
    /// @brief Reads the files of a process.
    ///
    /// @param held The process, stopped after its exec.
    ///
    /// @return The process.
    ///
    /// @retval `Err` A file cannot be read or understood.
    pub fn read(held: Held) -> Result<Self, String> {
        let directory = Path::new("/proc").join(held.pid.to_string());
        let path = |name: &str| directory.join(name);
        let failed =
            |name: &str, e: &dyn std::fmt::Display| format!("{}: {e}", path(name).display());
        let text = |name: &str| fs::read_to_string(path(name)).map_err(|e| failed(name, &e));

        let vector = fs::read(path("auxv")).map_err(|e| failed("auxv", &e))?;
        let auxiliary =
            |key| auxiliary(&vector, key).ok_or_else(|| failed("auxv", &format!("no entry {key}")));
        Ok(Self {
            memory: File::open(path("mem")).map_err(|e| failed("mem", &e))?,
            areas: parse_maps(&text("maps")?)?,
            rip: held.rip,
            program_headers: auxiliary(AT_PHDR)?,
            interpreter_base: auxiliary(AT_BASE)?,
            entry: auxiliary(AT_ENTRY)?,
            recorded: parse_stat(&text("stat")?)
                .ok_or_else(|| failed("stat", &"unexpected form"))?,
            directory,
        })
    }

    /// @brief Reads memory whatever its permissions are.
    ///
    /// @param address Address of the first byte.
    ///
    /// @param\[out\] buffer Receives the bytes.
    ///
    /// @return `true` if all of them were read.
    #[cfg(unix)]
    pub fn peek(&self, address: u64, buffer: &mut [u8]) -> bool {
        std::os::unix::fs::FileExt::read_exact_at(&self.memory, buffer, address).is_ok()
    }

    /// @brief Reads memory. There is no such file on this host.
    ///
    /// @param _address Address of the first byte.
    ///
    /// @param\[out\] _buffer Receives nothing.
    ///
    /// @return `false`.
    #[cfg(not(unix))]
    pub fn peek(&self, _address: u64, _buffer: &mut [u8]) -> bool {
        let _ = &self.memory;
        false
    }

    /// @brief Counts the memory that exists in a range of whole areas.
    ///
    /// An anonymous page that is neither in memory nor in swap was never
    /// touched, so it reads as zero.
    ///
    /// @param start First address.
    ///
    /// @param end First address after the range.
    ///
    /// @return KiB in memory and in swap.
    ///
    /// @retval `Err` `smaps` cannot be read or does not have the known form.
    pub fn resident(&self, start: u64, end: u64) -> Result<u64, String> {
        let path = self.directory.join("smaps");
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        resident(&text, start, end).ok_or(format!("{}: unexpected form", path.display()))
    }
}

/// @brief Adds up `Rss` and `Swap` of the areas in a range.
///
/// @param smaps Contents of `/proc/<pid>/smaps`.
///
/// @param start First address.
///
/// @param end First address after the range.
///
/// @return KiB.
///
/// @retval `None` The areas do not fill the range, or a number is missing.
fn resident(smaps: &str, start: u64, end: u64) -> Option<u64> {
    let mut total = 0_u64;
    let mut covered = 0_u64;
    let mut numbers = 0;
    let mut areas = 0;
    let mut inside = false;
    for line in smaps.lines() {
        let first = line.split(' ').next()?;
        if let Some((low, high)) = first.split_once('-') {
            let low = u64::from_str_radix(low, 16).ok()?;
            let high = u64::from_str_radix(high, 16).ok()?;
            inside = start <= low && high <= end;
            if inside {
                covered += high - low;
                areas += 1;
            }
        } else if inside && (first == "Rss:" || first == "Swap:") {
            total += line.split_whitespace().nth(1)?.parse::<u64>().ok()?;
            numbers += 1;
        }
    }
    (covered == end - start && numbers == 2 * areas).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// @brief The three kinds of lines are read.
    #[test]
    fn maps_are_parsed() {
        let text = "00400000-00401000 r-xp 00001000 00:2a 77   /tmp/a b\n\
                    7ffc0000-7ffd0000 rw-p 00000000 00:00 0    [stack]\n\
                    7ffe0000-7ffe1000 rw-p 00000000 00:00 0 \n";
        let areas = parse_maps(text).unwrap();
        let names: Vec<&str> = areas.iter().map(|area| area.name.as_str()).collect();
        assert_eq!(names, ["/tmp/a b", "[stack]", ""]);
        assert_eq!((areas[0].start, areas[0].end), (0x40_0000, 0x40_1000));
        assert_eq!((areas[0].flags.as_str(), areas[0].offset), ("r-xp", 0x1000));
        assert!(parse_maps("what").is_err());
    }

    /// @brief Fields are counted after the name, which can have parentheses.
    #[test]
    fn stat_is_parsed() {
        let numbers: Vec<String> = (4..=52).map(|field| field.to_string()).collect();
        let text = format!("1 (a) b) S {}", numbers.join(" "));
        let expected = Recorded {
            start_code: 26,
            end_code: 27,
            start_stack: 28,
            start_data: 45,
            end_data: 46,
            start_brk: 47,
        };
        assert_eq!(parse_stat(&text), Some(expected));
        assert_eq!(parse_stat("1 (a) S 4 5"), None);
    }

    /// @brief The vector is a list of pairs.
    #[test]
    fn auxiliary_vector() {
        let vector: Vec<u8> = [3_u64, 10, 9, 20, 0, 0]
            .into_iter()
            .flat_map(u64::to_le_bytes)
            .collect();
        assert_eq!(auxiliary(&vector, AT_ENTRY), Some(20));
        assert_eq!(auxiliary(&vector, AT_BASE), None);
    }

    /// @brief Only whole areas inside the range count, and they must fill it.
    #[test]
    fn resident_memory() {
        let text = "1000-3000 rw-p 0 0 0\nRss:   4 kB\nSwap:  8 kB\nVmFlags: rd\n\
                    3000-4000 rw-p 0 0 0\nRss:   1 kB\nSwap:  0 kB\n";
        assert_eq!(resident(text, 0x1000, 0x3000), Some(12));
        assert_eq!(resident(text, 0x1000, 0x4000), Some(13));
        assert_eq!(resident(text, 0x1000, 0x5000), None);
        assert_eq!(resident(text, 0x2000, 0x4000), None);
    }
}
