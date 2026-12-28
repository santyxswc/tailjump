/*
 * @file run_speed.rs
 * @brief Measures how many instructions per second a machine executes.
 * @details Run it from the root of the repository, after samples/build.sh if
 *          the stubs of UPX are wanted:
 *          ./dev.sh cargo run --release --locked -p tailjump --example run_speed
 *          Each program runs with the cache of decoded instructions, without
 *          it, with it and a hook that receives every event, with it in the
 *          unpacking engine, and with it and a trace of each level that is
 *          thrown away. The numbers are the best of several runs.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Measures how many instructions per second a machine executes.

use std::error::Error;
use std::ops::ControlFlow;
use std::time::Instant;

use tailjump_core::cpu::Cpu;
use tailjump_core::inst::Gpr;
use tailjump_core::machine::{After, Before, Budget, Exit, Hooks, Machine, Transfer, Write};
use tailjump_core::mem::{
    AddressSpace, Backing, Limits, Overlap, PAGE_SIZE, PageRange, Permissions,
};
use tailjump_decode_iced::IcedDecoder;
use tailjump_linux::binfmt::{Layout, load};
use tailjump_trace::{
    Branches, Coverage, Detail, Everything, Level, Limits as Room, Recorder, Sha256, Sink, Start,
    Writer,
};
use tailjump_unpack::{Config, Effects, Session, System};

/// @brief What an error of the example can be.
type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// @brief Files whose stub decompresses in memory that it asks for.
const STUBS: [&str; 2] = [
    "samples/out/blob-static.upx-4.2.4-nrv2e",
    "samples/out/blob-static.upx-4.2.4-lzma",
];

/// @brief Address of the programs.
const CODE: u64 = 0x40_0000;

/// @brief Address of the stack of the stubs, and its size.
const STACK: (u64, u64) = (0x7fff_f700_0000, 0x10_0000);

/// @brief How many times each measurement is taken.
const ROUNDS: usize = 7;

/// @brief Read, write and execute.
const RWX: Permissions = Permissions::READ
    .union(Permissions::WRITE)
    .union(Permissions::EXECUTE);

/// @brief Counts down from ten million.
const LOOP: [u8; 13] = [
    0xb9, 0x80, 0x96, 0x98, 0, // mov ecx, 10000000
    0x01, 0xc8, // add eax, ecx
    0xff, 0xc9, // dec ecx
    0x75, 0xfa, // jne to add
    0x0f, 0x05, // syscall
];

/// @brief Copies a page a thousand times.
const COPY: [u8; 28] = [
    0xbb, 0xe8, 3, 0, 0, // mov ebx, 1000
    0xbe, 0, 0x10, 0x40, 0, // mov esi, 0x401000
    0xbf, 0, 0x20, 0x40, 0, // mov edi, 0x402000
    0xb9, 0, 0x10, 0, 0, // mov ecx, 4096
    0xf3, 0xa4, // rep movsb
    0xff, 0xcb, // dec ebx
    0x75, 0xeb, // jne to mov esi
    0x0f, 0x05, // syscall
];

/// @brief Receives every event and counts them.
#[derive(Default)]
struct Counter(u64);

impl Counter {
    /// @brief Counts one.
    ///
    /// @return Always to continue.
    fn count(&mut self) -> ControlFlow<()> {
        self.0 += 1;
        ControlFlow::Continue(())
    }
}

impl Hooks for Counter {
    type Stop = ();

    /// @brief Counts it.
    ///
    /// @param _event Not used.
    ///
    /// @return Always to continue.
    fn before(&mut self, _event: &Before) -> ControlFlow<()> {
        self.count()
    }

    /// @brief Counts it.
    ///
    /// @param _event Not used.
    ///
    /// @return Always to continue.
    fn write(&mut self, _event: &Write) -> ControlFlow<()> {
        self.count()
    }

    /// @brief Counts it.
    ///
    /// @param _event Not used.
    ///
    /// @return Always to continue.
    fn transfer(&mut self, _event: &Transfer) -> ControlFlow<()> {
        self.count()
    }

    /// @brief Counts it.
    ///
    /// @param _event Not used.
    ///
    /// @return Always to continue.
    fn after(&mut self, _event: &After) -> ControlFlow<()> {
        self.count()
    }
}

/// @brief Throws a trace away.
struct Nowhere;

impl Sink for Nowhere {
    type Error = std::convert::Infallible;

    /// @brief Does nothing.
    ///
    /// @param _line Not used.
    ///
    /// @return Nothing.
    fn line(&mut self, _line: &str) -> std::result::Result<(), Self::Error> {
        Ok(())
    }
}

/// @brief Makes a recorder of a trace that has no limit.
///
/// @param detail How much the trace has.
///
/// @return The recorder.
fn recorder<L: Level>(detail: Detail) -> Recorder<Nowhere, L> {
    let start = Start {
        detail,
        format: String::new(),
        os: String::new(),
        arch: String::new(),
        sha256: Sha256::of(b""),
        size: 0,
        program: String::new(),
        entry: CODE,
        seed: None,
        limits: Room {
            instructions: 0,
            memory: 0,
            output: 0,
            trace: 0,
        },
    };
    let writer = Writer::new(Nowhere, u64::MAX, start);
    Recorder::new(Some((writer, detail)), Coverage::default(), CODE)
}

/// @brief Ends the analysis at the first system call.
#[derive(Clone)]
struct FirstCall;

impl System for FirstCall {
    type End = ();

    /// @brief Does not answer.
    ///
    /// @param _cpu Not used.
    ///
    /// @param _space Not used.
    ///
    /// @param _effects Not used.
    ///
    /// @return Always the end.
    fn call(
        &mut self,
        _cpu: &mut Cpu,
        _space: &mut AddressSpace,
        _effects: &mut Effects,
    ) -> ControlFlow<()> {
        ControlFlow::Break(())
    }
}

/// @brief Makes an empty address space.
///
/// @return The address space.
///
/// @retval `Err(_)` The layout is not valid. It does not happen.
fn space() -> Result<AddressSpace> {
    let limits = Limits {
        pages: 1 << 16,
        mapping_size: 1 << 40,
        mappings: 1000,
        object_size: 1 << 30,
        objects: 10,
    };
    let bounds = Layout::default().bounds().ok_or("no bounds")?;
    Ok(AddressSpace::new(bounds, limits))
}

/// @brief Makes a machine with a program and two pages after it.
///
/// @param code The program.
///
/// @return The machine.
///
/// @retval `Err(_)` It does not fit. It does not happen.
fn assembled(code: &[u8]) -> Result<Machine<IcedDecoder>> {
    let mut space = space()?;
    let range = PageRange::new(CODE, 3 * PAGE_SIZE)?;
    space.map(range, RWX, Backing::Anonymous, Overlap::Refuse)?;
    space.write(CODE, code)?;
    let mut cpu = Cpu::new();
    cpu.set_rip(CODE);
    Ok(Machine::new(cpu, space, IcedDecoder))
}

/// @brief Loads a file packed with UPX 4 and runs it until its stub is going to
/// decompress the second part of itself.
///
/// The stub opens its own file and asks for memory first. It does not look at
/// the first answer until later, and the second one is given here by hand,
/// because there is no simulated kernel yet.
///
/// @param path The file.
///
/// @return The machine.
///
/// @retval `Err(_)` It cannot be read, or its stub does something else.
fn stub(path: &str) -> Result<Machine<IcedDecoder>> {
    let file = std::fs::read(path)?;
    let mut space = space()?;
    let elf = tailjump_elf::parse(&file)?;
    let image = load(&file, &elf, &mut space, &Layout::default())?;
    let stack = PageRange::new(STACK.0, STACK.1)?;
    space.map(stack, RWX, Backing::Anonymous, Overlap::Refuse)?;
    let mut cpu = Cpu::new();
    cpu.set_rip(image.entry);
    cpu.set_gpr(Gpr::Rsp, stack.end() - PAGE_SIZE);

    let mut machine = Machine::new(cpu, space, IcedDecoder);
    for number in [2, 9] {
        let exit = machine.run(&mut Budget::new(1000), &mut ());
        if exit != Exit::Syscall || machine.cpu().gpr(Gpr::Rax) != number {
            return Err(format!("unexpected stub: {exit:?}").into());
        }
    }
    let (cpu, space) = machine.parts_mut();
    let size = cpu.gpr(Gpr::Rsi).next_multiple_of(PAGE_SIZE);
    let range = PageRange::new(0x1000_0000, size)?;
    space.map(range, RWX, Backing::Anonymous, Overlap::Refuse)?;
    cpu.set_gpr(Gpr::Rax, range.start());
    Ok(machine)
}

/// @brief Runs a machine to its next system call, several times from the same
/// snapshot.
///
/// @param start The machine.
///
/// @param cache Size of the cache.
///
/// @param hooks Who observes.
///
/// @return The instructions executed, and the most millions of them in a second.
///
/// @retval `Err(_)` Something else ended the run.
#[allow(
    clippy::cast_precision_loss,
    reason = "the counts are far below 2^52, and the result is printed with one decimal"
)]
fn measure(
    start: &Machine<IcedDecoder>,
    cache: usize,
    hooks: &mut impl Hooks,
) -> Result<(u64, f64)> {
    let mut best: f64 = 0.0;
    let mut executed = 0;
    for _ in 0..ROUNDS {
        let mut machine = start.clone();
        machine.set_cache(cache);
        let clock = Instant::now();
        let exit = machine.run(&mut Budget::new(u64::MAX), hooks);
        let seconds = clock.elapsed().as_secs_f64();
        if !matches!(exit, Exit::Syscall) {
            return Err("it did not end in a system call".into());
        }
        executed = machine.executed() - start.executed();
        best = best.max(executed as f64 / seconds / 1e6);
    }
    Ok((executed, best))
}

/// @brief Runs a machine to its next system call inside the unpacking engine,
/// several times from the same snapshot.
///
/// @param start The machine.
///
/// @return The most millions of instructions in a second.
#[allow(
    clippy::cast_precision_loss,
    reason = "the counts are far below 2^52, and the result is printed with one decimal"
)]
fn measure_unpacking(start: &Machine<IcedDecoder>) -> f64 {
    let mut best: f64 = 0.0;
    for _ in 0..ROUNDS {
        let mut session = Session::new(start.clone(), FirstCall, Config::default()).start();
        let clock = Instant::now();
        let _ = session.run(&mut Budget::new(u64::MAX));
        let seconds = clock.elapsed().as_secs_f64();
        let executed = session.machine().executed() - start.executed();
        best = best.max(executed as f64 / seconds / 1e6);
    }
    best
}

/// @brief Runs a machine to its next system call with a trace of every
/// instruction, several times from the same snapshot.
///
/// @param start The machine.
///
/// @return The most millions of instructions in a second.
#[allow(
    clippy::cast_precision_loss,
    reason = "the counts are far below 2^52, and the result is printed with one decimal"
)]
fn measure_instructions(start: &Machine<IcedDecoder>) -> f64 {
    let mut best: f64 = 0.0;
    for _ in 0..ROUNDS {
        let mut machine = start.clone();
        let mut recorder = recorder::<Everything>(Detail::Instructions);
        let mut budget = Budget::new(5_000_000);
        let clock = Instant::now();
        while let Exit::Hook(_) = machine.run(&mut budget, &mut recorder) {
            recorder.look(machine.cpu(), machine.space());
        }
        let seconds = clock.elapsed().as_secs_f64();
        let executed = machine.executed() - start.executed();
        best = best.max(executed as f64 / seconds / 1e6);
    }
    best
}

/// @brief Measures every program and prints a table.
///
/// @return Nothing.
///
/// @retval `Err(_)` A program did not run as expected.
fn main() -> Result<()> {
    let mut programs = vec![
        ("counting loop".to_owned(), assembled(&LOOP)?),
        ("rep movsb".to_owned(), assembled(&COPY)?),
    ];
    for path in STUBS {
        match stub(path) {
            Ok(machine) => programs.push((path.replace("samples/out/", ""), machine)),
            Err(error) => eprintln!("{path}: left out: {error}"),
        }
    }
    println!("Millions of instructions per second:\n");
    println!(
        "| Program | Instructions | Cache | No cache | Every event | Unpacking engine | Trace of blocks | Trace of instructions |"
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |");
    for (name, machine) in &programs {
        let size = Machine::<IcedDecoder>::DEFAULT_CACHE;
        let (executed, with) = measure(machine, size, &mut ())?;
        let (_, without) = measure(machine, 0, &mut ())?;
        let (_, observed) = measure(machine, size, &mut Counter::default())?;
        let followed = measure_unpacking(machine);
        let (_, blocks) = measure(machine, size, &mut recorder::<Branches>(Detail::Blocks))?;
        let instructions = measure_instructions(machine);
        println!(
            "| {name} | {executed} | {with:.1} | {without:.1} | {observed:.1} | {followed:.1} | {blocks:.1} | {instructions:.1} |"
        );
    }
    Ok(())
}
