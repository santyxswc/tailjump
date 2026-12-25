/*
 * @file compare.rs
 * @brief Compares the memory of a process with the memory that the loader
 *        makes.
 * @author Santiago Caicedo
 * @date 2026-12-25
 * @since 0.2.0
 * @copyright Apache-2.0
 */

//! @brief Compares the memory of a process with the memory that the loader
//! makes: the mappings, every byte of them, and the addresses that the kernel
//! records.

use std::collections::BTreeMap;

use tailjump_core::mem::{
    AddressSpace, Backing, Limits, Overlap, PAGE_SIZE, PageId, PageRange, Permissions,
};
use tailjump_elf::Elf;
use tailjump_linux::binfmt::{Image, Layout, LoadError, load};

use super::cases::{INTERPRETER, SECTION_FIELDS};
use super::placement::Policy;
use super::process::{Area, Process};

/// @brief One page of content.
type Page = [u8; 4096];
/// @brief A larger anonymous mapping is not read. The kernel says that none of
/// its pages exists, which means that all of them are zero.
const LARGEST_READ: u64 = 16 << 20;
/// @brief Pages past the end of the file that are tried, in one mapping. Of the
/// others only the last one is.
const PAGES_PAST_THE_END: u64 = 4096;
/// @brief Differences reported for one file.
const MOST_DIFFERENCES: usize = 5;
/// @brief Permissions that mark the place of the stack in the address space. No
/// segment has them, because the loader adds `READ`.
const STACK_MARK: Permissions = Permissions::EXECUTE;

/// @brief Loads a file with the loader under test.
///
/// @param data The file.
///
/// @param elf Its headers.
///
/// @param layout The layout.
///
/// @param stack Where the stack is, if it is known.
///
/// @return The memory and the description of the image.
///
/// @retval `Err` The loader fails.
pub fn emulate(
    data: &[u8],
    elf: &Elf<'_>,
    layout: &Layout,
    stack: Option<PageRange>,
) -> Result<(AddressSpace, Image), LoadError> {
    let limits = Limits {
        pages: 1 << 20,
        mapping_size: u64::MAX,
        mappings: 1 << 16,
        object_size: 1 << 32,
        objects: 1,
    };
    let bounds = layout.bounds().expect("the machine has usable addresses");
    let mut space = AddressSpace::new(bounds, limits);
    if let Some(stack) = stack {
        space
            .map(stack, STACK_MARK, Backing::Anonymous, Overlap::Refuse)
            .expect("the address space is empty");
    }
    let image = load(data, elf, &mut space, layout)?;
    Ok((space, image))
}

/// @brief A range with one set of permissions and one continuous backing.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Span {
    /// @brief First address.
    start: u64,
    /// @brief First address after it.
    end: u64,
    /// @brief The permissions as `rwx`.
    permissions: String,
    /// @brief Offset in the file, or `None` for anonymous memory.
    offset: Option<u64>,
}

impl Span {
    /// @brief Writes the range for a report.
    ///
    /// @return Addresses, permissions and backing.
    fn text(&self) -> String {
        let backing = self
            .offset
            .map_or("anonymous".into(), |offset| format!("file+{offset:#x}"));
        format!(
            "{:#x}-{:#x} {} {backing}",
            self.start, self.end, self.permissions
        )
    }
}

/// @brief Joins the ranges that continue each other.
///
/// Whether two areas of the kernel are one depends on its bookkeeping, and
/// makes no difference to an access.
///
/// @param spans The ranges in order.
///
/// @return The ranges, and how many disappeared.
fn join(spans: Vec<Span>) -> (Vec<Span>, usize) {
    let before = spans.len();
    let mut joined: Vec<Span> = Vec::new();
    for span in spans {
        if let Some(last) = joined.last_mut()
            && last.end == span.start
            && last.permissions == span.permissions
            && last.offset.map(|offset| offset + (last.end - last.start)) == span.offset
        {
            last.end = span.end;
        } else {
            joined.push(span);
        }
    }
    let gone = before - joined.len();
    (joined, gone)
}

/// @brief What a comparison counted and found. Several add up.
#[derive(Debug, Default)]
pub struct Findings {
    /// @brief Mappings compared.
    pub mappings: usize,
    /// @brief Bytes read on both sides and compared.
    pub bytes: u64,
    /// @brief Bytes of large anonymous mappings without any page.
    pub untouched: u64,
    /// @brief Pages past the end of the file, inaccessible on both sides.
    pub inaccessible: u64,
    /// @brief Pages past the end of the file that were not tried.
    pub untried: u64,
    /// @brief Areas of the kernel joined with the one before them.
    pub joined: usize,
    /// @brief Areas to which the loader adds the permission to read.
    pub read_added: usize,
    /// @brief Areas that do not come from the program, by name.
    pub excluded: BTreeMap<&'static str, usize>,
    /// @brief Processes from which a number of the layout was taken.
    pub solved: BTreeMap<&'static str, usize>,
    /// @brief Numbers that randomization moved: how many, and the smallest and
    /// the largest distance from the place without it.
    pub random: BTreeMap<&'static str, (usize, u64, u64)>,
    /// @brief Whether the file took the place of the top of the stack, and
    /// nothing was compared.
    pub stack_replaced: bool,
    /// @brief What differs.
    pub differences: Vec<String>,
}

impl Findings {
    /// @brief Adds a difference, up to a maximum.
    ///
    /// @param text What differs.
    fn differ(&mut self, text: String) {
        if self.differences.len() < MOST_DIFFERENCES {
            self.differences.push(text);
        }
    }

    /// @brief Records a number that randomization moved.
    ///
    /// @param name What it is.
    ///
    /// @param distance How far.
    fn moved(&mut self, name: &'static str, distance: u64) {
        let (count, least, most) = self.random.entry(name).or_insert((0, u64::MAX, 0));
        *count += 1;
        *least = distance.min(*least);
        *most = distance.max(*most);
    }

    /// @brief Adds the counts of another comparison. Its differences are
    /// reported apart.
    ///
    /// @param other The other one.
    pub fn add(&mut self, other: &Self) {
        self.mappings += other.mappings;
        self.bytes += other.bytes;
        self.untouched += other.untouched;
        self.inaccessible += other.inaccessible;
        self.untried += other.untried;
        self.joined += other.joined;
        self.read_added += other.read_added;
        for (name, count) in &other.excluded {
            *self.excluded.entry(name).or_default() += count;
        }
        for (name, count) in &other.solved {
            *self.solved.entry(name).or_default() += count;
        }
        for (name, (count, least, most)) in &other.random {
            let entry = self.random.entry(name).or_insert((0, u64::MAX, 0));
            entry.0 += count;
            entry.1 = entry.1.min(*least);
            entry.2 = entry.2.max(*most);
        }
    }
}

/// @brief Says why an area does not come from the program.
///
/// @param area The area.
///
/// @return The name of the reason, or `None` if it has to be compared.
fn exclusion(area: &Area) -> Option<&'static str> {
    let own = |name: &str| {
        area.name
            .strip_suffix(name)
            .is_some_and(|rest| rest.ends_with('/'))
    };
    match area.name.as_str() {
        "[stack]" => Some("stack"),
        "[vdso]" => Some("vdso"),
        "[vvar]" | "[vvar_vclock]" => Some("vvar"),
        "[vsyscall]" => Some("vsyscall"),
        _ if own(INTERPRETER) => Some("interpreter"),
        _ => None,
    }
}

/// @brief Turns the memory map of a process into the ranges to compare.
///
/// @param areas The memory map.
///
/// @param program Path of the program.
///
/// @param findings Receives what was excluded and changed.
///
/// @return The ranges of the program.
fn measured_spans(areas: &[Area], program: &str, findings: &mut Findings) -> Vec<Span> {
    let mut spans = Vec::new();
    for area in areas {
        let is_program = area.name == program;
        if !is_program && let Some(reason) = exclusion(area) {
            *findings.excluded.entry(reason).or_default() += 1;
            continue;
        }
        if !is_program && !area.name.is_empty() {
            findings.differ(format!("there is an unknown area {:?}", area.name));
            continue;
        }
        let mut permissions = area.flags.get(..3).unwrap_or_default().to_owned();
        if !area.flags.ends_with('p') {
            findings.differ(format!("the area at {:#x} is not private", area.start));
        }
        // The loader adds what the page tables of x86-64 give anyway.
        if permissions.starts_with('-') && permissions != "---" {
            permissions.replace_range(..1, "r");
            findings.read_added += 1;
        }
        spans.push(Span {
            start: area.start,
            end: area.end,
            permissions,
            offset: is_program.then_some(area.offset),
        });
    }
    let (spans, joined) = join(spans);
    findings.joined += joined;
    spans
}

/// @brief Lists the ranges that the loader made.
///
/// @param space The memory.
///
/// @return The ranges, without the mark of the stack.
fn loaded_spans(space: &AddressSpace) -> Vec<Span> {
    let spans = space
        .mappings()
        .filter(|mapping| mapping.permissions != STACK_MARK)
        .map(|mapping| Span {
            start: mapping.range.start(),
            end: mapping.range.end(),
            permissions: mapping.permissions.to_string(),
            offset: mapping.backing.object().map(|(_, offset)| offset),
        })
        .collect();
    join(spans).0
}

/// @brief A comparison in progress.
struct Comparison<'a> {
    /// @brief The process.
    process: &'a Process,
    /// @brief The memory of the loader.
    space: &'a AddressSpace,
    /// @brief The results.
    findings: Findings,
    /// @brief Pages of the loader that are copies made by the mapping.
    copies: usize,
}

impl Comparison<'_> {
    /// @brief Compares one page.
    ///
    /// @param address Its first address.
    ///
    /// @param kernel What the kernel has there, if it can be read.
    fn page(&mut self, address: u64, kernel: Option<&Page>) {
        let mut buffer = [0; 4096];
        let loader = self.space.peek(address, &mut buffer).ok().map(|()| &buffer);
        if let Ok(version) = self.space.page_at(address)
            && matches!(version.page, PageId::Private { .. })
        {
            self.copies += 1;
        }
        match (kernel, loader) {
            (None, None) => self.findings.inaccessible += 1,
            (Some(kernel), Some(loader)) => {
                self.findings.bytes += PAGE_SIZE;
                if kernel != loader
                    && let Some((at, (found, made))) = (address..)
                        .zip(kernel.iter().zip(loader))
                        .find(|(_, (found, made))| found != made)
                {
                    self.findings.differ(format!(
                        "the byte at {at:#x} is {found:#04x} and the loader has {made:#04x}"
                    ));
                }
            }
            (kernel, _) => {
                let (can, cannot) = if kernel.is_some() {
                    ("process", "loader")
                } else {
                    ("loader", "process")
                };
                self.findings.differ(format!(
                    "the page at {address:#x} can be read in the {can} and not in the {cannot}"
                ));
            }
        }
    }

    /// @brief Compares every page of a range.
    ///
    /// @param start First address.
    ///
    /// @param end First address after the range.
    fn pages(&mut self, start: u64, end: u64) {
        let mut chunk = vec![[0; 4096]; 64];
        let mut address = start;
        while address < end {
            let left = usize::try_from((end - address) / PAGE_SIZE).unwrap_or(usize::MAX);
            let count = left.min(chunk.len());
            let pages = &mut chunk[..count];
            // One page that cannot be read makes the whole read fail.
            let whole = self.process.peek(address, pages.as_flattened_mut());
            for page in pages {
                let readable = whole || self.process.peek(address, page);
                self.page(address, readable.then_some(&*page));
                address += PAGE_SIZE;
            }
        }
    }

    /// @brief Compares the content of a range that both sides have.
    ///
    /// @param span The range.
    ///
    /// @param file_size Size of the file.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err` The memory of the process cannot be examined.
    fn content(&mut self, span: &Span, file_size: u64) -> Result<(), String> {
        let size = span.end - span.start;
        let Some(offset) = span.offset else {
            if size <= LARGEST_READ {
                self.pages(span.start, span.end);
                return Ok(());
            }
            let resident = self.process.resident(span.start, span.end)?;
            if resident != 0 {
                self.findings
                    .differ(format!("{resident} KiB of {} are in use", span.text()));
            }
            self.findings.untouched += size;
            return Ok(());
        };
        let in_file = file_size
            .saturating_sub(offset)
            .next_multiple_of(PAGE_SIZE)
            .saturating_add(PAGES_PAST_THE_END * PAGE_SIZE);
        if size <= in_file {
            self.pages(span.start, span.end);
        } else {
            self.pages(span.start, span.start + in_file);
            self.pages(span.end - PAGE_SIZE, span.end);
            self.findings.untried += (size - in_file) / PAGE_SIZE - 1;
        }
        Ok(())
    }

    /// @brief Compares the addresses that the kernel recorded.
    ///
    /// @param image What the loader says.
    fn addresses(&mut self, image: &Image) {
        let recorded = self.process.recorded;
        let mut pairs = vec![
            ("AT_ENTRY", self.process.entry, image.entry),
            (
                "AT_PHDR",
                self.process.program_headers,
                image.program_headers,
            ),
            ("start_code", recorded.start_code, image.code.start),
            ("end_code", recorded.end_code, image.code.end),
            ("start_data", recorded.start_data, image.data.start),
            ("end_data", recorded.end_data, image.data.end),
        ];
        // With an interpreter these two are its own.
        if image.interpreter.is_none() {
            pairs.push(("rip", self.process.rip, image.entry));
            pairs.push(("AT_BASE", self.process.interpreter_base, 0));
        }
        for (name, measured, loaded) in pairs {
            if measured != loaded {
                self.findings.differ(format!(
                    "{name} is {measured:#x} and the loader says {loaded:#x}"
                ));
            }
        }
        let stack = self
            .process
            .areas
            .iter()
            .find(|area| area.name == "[stack]");
        if let Some(stack) = stack
            && stack.flags.contains('x') != image.executable_stack
        {
            self.findings.differ(format!(
                "the stack is {} and the loader says executable: {}",
                stack.flags, image.executable_stack
            ));
        }
    }
}

/// @brief Tells whether a segment of the file took the place of the top of the
/// stack.
///
/// The kernel makes the stack before it maps the file, and writes the
/// arguments of the program there after it. A segment with an address of its
/// own can replace those pages in between. The process then has the arguments
/// inside the pages of the file, and what is left of the stack below has lost
/// its name. The loader does not make the stack yet, so there is nothing to
/// compare such a process with.
///
/// @param areas The memory map of the process.
///
/// @param top `start_stack`, where the kernel wrote the arguments.
///
/// @param program Path of the program.
///
/// @return `true` if that address is in a mapping of the file.
fn replaces_stack(areas: &[Area], top: u64, program: &str) -> bool {
    areas
        .iter()
        .find(|area| area.start <= top && top < area.end)
        .is_some_and(|area| area.name == program)
}

/// @brief Compares a process that has completed its exec with the loader.
///
/// @param process The process.
///
/// @param program Path of the program.
///
/// @param data Its contents.
///
/// @param elf Its headers.
///
/// @param policy What decides the addresses.
///
/// @return What was found.
///
/// @retval `Err` The process cannot be examined.
pub fn compare(
    process: &Process,
    program: &str,
    data: &[u8],
    elf: &Elf<'_>,
    policy: &Policy,
) -> Result<Findings, String> {
    let mut findings = Findings::default();
    if replaces_stack(&process.areas, process.recorded.start_stack, program) {
        findings.stack_replaced = true;
        return Ok(findings);
    }
    let failed = |mut findings: Findings, text: String| {
        findings.differ(text);
        Ok(findings)
    };
    let solution = match policy.solve(elf, process.entry) {
        Ok(solution) => solution,
        Err(text) => return failed(findings, text),
    };
    let layout = solution.layout;
    if let Some(number) = solution.solved {
        findings.solved.insert(number.name(), 1);
        if let Some(distance) = solution.distance {
            findings.moved(number.name(), distance);
        }
    }
    let stack = process
        .areas
        .iter()
        .find(|area| area.name == "[stack]")
        .and_then(|area| PageRange::new(area.start, area.end - area.start).ok());
    let (space, image) = match emulate(data, elf, &layout, stack) {
        Ok(result) => result,
        Err(error) => return failed(findings, format!("the loader fails: {error}")),
    };
    match policy.compare_break(image.program_break, process.recorded.start_brk) {
        Ok(distance) if policy.randomized => {
            // The heap of the first kind starts at a constant of the layout, so
            // the smallest distance says how well that constant is known.
            let at_base = image.program_break == layout.dynamic_base.next_multiple_of(PAGE_SIZE);
            let name = if at_base {
                "program break at dynamic_base"
            } else {
                "program break after the image"
            };
            findings.moved(name, distance);
        }
        Ok(_) => {}
        Err(text) => findings.differ(text),
    }

    let measured = measured_spans(&process.areas, program, &mut findings);
    let loaded = loaded_spans(&space);
    let mut comparison = Comparison {
        process,
        space: &space,
        findings,
        copies: 0,
    };
    comparison.addresses(&image);
    for span in measured.iter().filter(|span| !loaded.contains(span)) {
        comparison
            .findings
            .differ(format!("only in the process: {}", span.text()));
    }
    for span in loaded.iter().filter(|span| !measured.contains(span)) {
        comparison
            .findings
            .differ(format!("only in the loader: {}", span.text()));
    }
    let file_size = data.len() as u64;
    for span in measured.iter().filter(|span| loaded.contains(span)) {
        comparison.findings.mappings += 1;
        comparison.content(span, file_size)?;
    }
    // The large anonymous mappings were not read here either. If there are no
    // pages but those of the file and the copies seen above, they are zero.
    let expected = data.len().div_ceil(4096) + comparison.copies;
    if comparison.findings.differences.is_empty() && space.pages_in_use() != expected {
        comparison.findings.differ(format!(
            "the loader has {} pages and {expected} are accounted for",
            space.pages_in_use()
        ));
    }
    Ok(comparison.findings)
}

/// @brief Compares what the loader makes of a file and of its copy without
/// section table.
///
/// @param data The file.
///
/// @param copy The copy.
///
/// @param layout The layout.
///
/// @return Bytes compared. Those of the destroyed fields, which are different
/// in the file and are mapped with it, are not among them. `None` if both fail
/// in the same way.
///
/// @retval `Err` What differs.
pub fn compare_copy(data: &[u8], copy: &[u8], layout: &Layout) -> Result<Option<u64>, String> {
    let run = |data| {
        let elf = tailjump_elf::parse(data).map_err(|refusal| refusal.to_string())?;
        emulate(data, &elf, layout, None).map_err(|error| error.to_string())
    };
    let ((space, image), (space2, image2)) = match (run(data), run(copy)) {
        (Ok(one), Ok(two)) => (one, two),
        (Err(one), Err(two)) if one == two => return Ok(None),
        _ => return Err("only one of the two loads".into()),
    };
    if image != image2 || !space.mappings().eq(space2.mappings()) {
        return Err("the mappings or the addresses are different".into());
    }
    if space.pages_in_use() != space2.pages_in_use() {
        return Err("the number of pages is different".into());
    }
    let mut compared = 0;
    for mapping in space.mappings() {
        // Pages past the end of the file, and anonymous ones, are not in use.
        let Some((_, offset)) = mapping.backing.object() else {
            continue;
        };
        let in_file = (data.len() as u64)
            .saturating_sub(offset)
            .next_multiple_of(PAGE_SIZE);
        let start = mapping.range.start();
        let end = mapping.range.end().min(start.saturating_add(in_file));
        for address in (start..end).step_by(4096) {
            let mut pages = [[0; 4096]; 2];
            let [one, two] = &mut pages;
            let read = space
                .peek(address, one)
                .and_then(|()| space2.peek(address, two));
            read.map_err(|fault| fault.to_string())?;
            compared += PAGE_SIZE;
            if offset + (address - start) == 0 {
                for (at, size) in SECTION_FIELDS {
                    one[at..at + size].fill(0);
                    two[at..at + size].fill(0);
                    compared -= size as u64;
                }
            }
            if one != two {
                return Err(format!("the page at {address:#x} is different"));
            }
        }
    }
    Ok(Some(compared))
}

#[cfg(test)]
mod tests {
    use super::super::cases;
    use super::super::process::parse_maps;
    use super::*;

    /// @brief A memory map with everything that a process has.
    const MAPS: &str = "\
400000-401000 r-xp 00000000 00:2a 1 /tmp/d/prog
401000-402000 r-xp 00001000 00:2a 1 /tmp/d/prog
402000-403000 -w-p 00000000 00:00 0 
7f0000000000-7f0000001000 r-xp 00000000 00:2a 2 /tmp/d/zz_interp_exit7
7ffffffde000-7ffffffff000 rw-p 00000000 00:00 0 [stack]
7fffffffa000-7fffffffc000 r--p 00000000 00:00 0 [vvar]
7fffffffc000-7fffffffe000 r-xp 00000000 00:00 0 [vdso]
ffffffffff600000-ffffffffff601000 --xp 00000000 00:00 0 [vsyscall]
";

    /// @brief What is not of the program is excluded by name, and the rest is
    /// joined and gets the permission to read.
    #[test]
    fn a_memory_map_is_classified() {
        let mut findings = Findings::default();
        let areas = parse_maps(MAPS).unwrap();
        let spans = measured_spans(&areas, "/tmp/d/prog", &mut findings);
        let texts: Vec<String> = spans.iter().map(Span::text).collect();
        assert_eq!(
            texts,
            [
                "0x400000-0x402000 r-x file+0x0",
                "0x402000-0x403000 rw- anonymous"
            ]
        );
        assert_eq!((findings.joined, findings.read_added), (1, 1));
        let excluded: Vec<&str> = findings.excluded.keys().copied().collect();
        assert_eq!(
            excluded,
            ["interpreter", "stack", "vdso", "vsyscall", "vvar"]
        );
        assert_eq!(findings.differences.len(), 0);
    }

    /// @brief A file is in the place of the stack only if the address of the
    /// arguments is in one of its mappings.
    #[test]
    fn a_replaced_stack_is_recognized() {
        let areas = parse_maps(MAPS).unwrap();
        assert!(!replaces_stack(&areas, 0x7fff_ffff_ee30, "/tmp/d/prog"));
        assert!(!replaces_stack(&areas, 0x1000, "/tmp/d/prog"));
        // What CI saw on a machine with five-level page tables: a segment at
        // the last page below the map window, and the rest of the stack
        // without its name.
        let replaced = "\
400000-402000 r-xp 00000000 00:2a 1 /tmp/d/prog
7ffffffde000-7fffffffe000 rw-p 00000000 00:00 0 
7fffffffe000-7ffffffff000 rwxp 00002000 00:2a 1 /tmp/d/prog
7ffffffff000-800000001000 rwxp 00000000 00:00 0 
";
        let areas = parse_maps(replaced).unwrap();
        assert!(replaces_stack(&areas, 0x7fff_ffff_ee30, "/tmp/d/prog"));
        assert!(!replaces_stack(&areas, 0x7fff_ffff_ee30, "/tmp/d/other"));
        assert!(!replaces_stack(&areas, 0x7fff_fffd_f000, "/tmp/d/prog"));
    }

    /// @brief An area that nobody expects is a difference, not an exclusion.
    #[test]
    fn unknown_areas_are_differences() {
        for name in ["[heap]", "[new]", "/tmp/d/other", "/tmp/d/xzz_interp_exit7"] {
            let mut findings = Findings::default();
            let line = format!("400000-401000 rw-p 00000000 00:00 0 {name}\n");
            let areas = parse_maps(&line).unwrap();
            let spans = measured_spans(&areas, "/tmp/d/prog", &mut findings);
            assert_eq!(spans.len(), 0);
            assert_eq!(findings.differences.len(), 1, "{name}");
        }
    }

    /// @brief Copies without section table are the same image, and a copy with
    /// another change is not.
    #[test]
    fn copies_are_compared() {
        let layout = Layout::default();
        let mut loaded = 0;
        for (name, data) in cases::all() {
            for value in [0, 0xff] {
                let copy = cases::without_sections(&data, value);
                let compared = compare_copy(&data, &copy, &layout).expect(&name);
                loaded += usize::from(compared.is_some());
            }
        }
        assert!(loaded > 100, "{loaded}");
        let data = cases::interpreter();
        for at in [39, 48, 0x800] {
            let mut copy = data.clone();
            copy[at] ^= 0x10;
            assert!(compare_copy(&data, &copy, &layout).is_err(), "{at}");
        }
    }
}
