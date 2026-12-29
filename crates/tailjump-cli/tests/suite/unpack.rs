/*
 * @file unpack.rs
 * @brief Tests of the unpack command.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief Tests of the unpack command.

use std::fs;

use crate::library_packer::{LibraryPacker, library};
use crate::mutation::mutate;
use crate::observing::{free, text};
use crate::packer::{LINKER, Packer};
use crate::random::Random;
use crate::support::{command, complaint, json, program, program_with, stdout, write};

/// @brief Writes `exit(7)` in memory and jumps to it.
///
/// @return The file.
pub fn packed() -> Vec<u8> {
    // mov rax, imm64; mov [0x400180], rax; mov dword [0x400188], imm32;
    // mov ecx, 0x400180; jmp rcx
    let code = b"\x48\xb8\xb8\x3c\0\0\0\x40\xb7\x07\x48\x89\x04\x25\x80\x01\x40\0\
        \xc7\x04\x25\x88\x01\x40\0\x0f\x05\0\0\xb9\x80\x01\x40\0\xff\xe1";
    program_with(code, 0x200)
}

#[test]
fn the_program_is_written_with_its_report() {
    let path = write("unpack-hello", &packed());
    let (out, report) = (free("unpack-hello.out"), free("unpack-hello.json"));
    let arguments = ["-o", text(&out), "--report", text(&report)];
    let output = command("unpack", &path, &arguments);
    assert_eq!(output.stderr, b"");
    let shown = stdout(output, 0);
    let expected = format!(
        "file         {}\nconfinement  Landlock and seccomp\nverdict      confirmed, the program starts at 0x400180\npacker type  I\noutcome      exited with code 7\ninstructions 8\n\nrebuilt      {}\n",
        path.display(),
        out.display()
    );
    assert!(shown.starts_with(&expected), "{shown}");
    assert!(shown.contains("\nwarning      "), "{shown}");
    assert!(shown.contains("  last_transition: "), "{shown}");

    // The two reports are one, and it says what the file is.
    let written = fs::read_to_string(&report).expect("it was written");
    let again = command("unpack", &path, &["--format", "json"]);
    assert_eq!(stdout(again, 0), written);
    let written = json(&written);
    assert_eq!(written["schema"], "tailjump.unpack/1");
    let rebuilt = fs::read(&out).expect("it was written");
    assert_eq!(written["file"]["size"], rebuilt.len());

    // The file is the program.
    let shown = stdout(command("run", &out, &[]), 0);
    assert!(shown.contains("exited with code 7\n"), "{shown}");
}

#[cfg(unix)]
#[test]
fn nobody_can_execute_the_program_and_only_its_owner_reads_it() {
    use std::os::unix::fs::PermissionsExt;

    let path = write("unpack-mode", &packed());
    let (out, report) = (free("unpack-mode.out"), free("unpack-mode.json"));
    let arguments = ["-o", text(&out), "--report", text(&report)];
    stdout(command("unpack", &path, &arguments), 0);
    for file in [out, report] {
        let mode = fs::metadata(file).expect("it exists").permissions().mode();
        assert_eq!(mode & 0o7777, 0o600);
    }
}

#[test]
fn a_file_that_exists_is_not_touched() {
    let path = write("unpack-exists", &packed());
    let old = write("unpack-exists.out", b"mine");
    for option in ["--output", "--report"] {
        let output = command("unpack", &path, &[option, text(&old)]);
        let line = complaint(&output, 1);
        assert!(line.ends_with("exists already, and it is not overwritten"));
        assert_eq!(fs::read(&old).expect("it is there"), b"mine");
    }
    // The report cannot take the place of the program that was just written.
    let same = free("unpack-same.out");
    let arguments = ["-o", text(&same), "--report", text(&same)];
    complaint(&command("unpack", &path, &arguments), 1);
    let kept = fs::read(&same).expect("the first one");
    assert!(kept.starts_with(b"\x7fELF"));
}

#[cfg(unix)]
#[test]
fn a_link_is_not_followed() {
    use std::os::unix::fs::symlink;

    let path = write("unpack-link", &packed());
    let target = free("unpack-link.target");
    let link = free("unpack-link.out");
    // It leads nowhere, and later to a file.
    symlink(&target, &link).expect("it can be made");
    let run = || command("unpack", &path, &["-o", text(&link)]);
    complaint(&run(), 1);
    assert!(fs::symlink_metadata(&target).is_err());
    write("unpack-link.target", b"mine");
    complaint(&run(), 1);
    assert_eq!(fs::read(&target).expect("it is there"), b"mine");
}

#[test]
fn a_directory_that_does_not_exist_is_an_error() {
    let path = write("unpack-nowhere", &packed());
    let line = complaint(
        &command("unpack", &path, &["-o", "/nonexistent/\x1b[2Jfile"]),
        1,
    );
    assert!(line.contains(r"cannot write /nonexistent/\x1b[2Jfile: "));
}

#[test]
fn a_program_that_is_not_packed_gives_no_file() {
    let path = write("unpack-plain", &program(None));
    let out = free("unpack-plain.out");
    let output = command("unpack", &path, &["-o", text(&out)]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("no entry point is confirmed"), "{errors}");
    let shown = stdout(output, 8);
    assert!(
        shown.contains("\nverdict      it executed no code"),
        "{shown}"
    );
    assert!(fs::symlink_metadata(&out).is_err());
}

#[test]
fn the_analyst_chooses_the_entry_point() {
    let path = write("unpack-choice", &packed());
    // The second instruction of what is hidden.
    let output = command("unpack", &path, &["--oep", "0x400185"]);
    let shown = stdout(output, 0);
    assert!(shown.contains("chosen, the program starts at 0x400185"));
    assert!(shown.contains("not written, there is no --output"));
    let out = free("unpack-choice.out");
    let output = command("unpack", &path, &["--oep", "1", "-o", text(&out)]);
    stdout(output, 8);
    assert!(fs::symlink_metadata(&out).is_err());
}

#[test]
fn files_that_do_not_start_are_explained_as_in_run() {
    let path = write("unpack-text", b"#!/bin/sh\n");
    complaint(&command("unpack", &path, &[]), 3);
    let path = write("unpack-loader", &program(Some(b"/lib/ld.so\0")));
    complaint(&command("unpack", &path, &[]), 6);
}

#[test]
fn mutated_files_unpack_to_a_documented_end() {
    let mut random = Random::new(0x2026_1227_0000_0004);
    let mut codes = [0; 9];
    let limits = ["--max-instructions", "10000", "--format", "json"];
    for round in 0..1000 {
        let mut file = packed();
        for _ in 0..=random.below(4) {
            mutate(&mut file, &mut random);
        }
        let output = command("unpack", &write("mutation-unpack", &file), &limits);
        let code = output.status.code().expect("no signal ends it");
        let schema = match code {
            0 | 8 => "tailjump.unpack/1",
            3 | 4 => "tailjump.error/1",
            _ => panic!("round {round} ended with {}", output.status),
        };
        let report = json(&stdout(output, code));
        assert_eq!(report["schema"], schema, "round {round}");
        assert_eq!(report["file"].is_object(), code == 0, "round {round}");
        codes[usize::try_from(code).expect("positive")] += 1;
    }
    println!("exit codes: {codes:?}");
    assert!([0, 3, 8].iter().all(|code| codes[*code] > 20), "{codes:?}");
}

#[test]
fn a_dynamic_program_is_handed_to_its_linker() {
    let packer = Packer::honest();
    let path = write("unpack-dynamic", &packer.pack());
    let out = free("unpack-dynamic.out");
    let output = command("unpack", &path, &["--clear-env", "-o", text(&out)]);
    assert_eq!(output.stderr, b"");
    let shown = stdout(output, 0);
    for line in [
        "verdict      handed off, the dynamic program starts at 0x500140",
        "outcome      it was about to start the dynamic linker of the original program",
        "linker       /lib64/ld-linux-x86-64.so.2",
        "source       a stand-in that does nothing, because no file was given",
        "entry        0x500140",
        "header       the original one",
    ] {
        assert!(shown.lines().any(|shown| shown == line), "{line}: {shown}");
    }
    assert_eq!(fs::read(&out).expect("it was written"), packer.program);

    // Any file with an entry point will do. This one starts in the first page.
    let linker = write("unpack-dynamic.linker", &packed());
    let name = String::from_utf8_lossy(LINKER);
    let given = format!("{}={}", name.trim_end_matches('\0'), linker.display());
    let mut packer = packer;
    packer.jump = 0x100;
    let path = write("unpack-dynamic-given", &packer.pack());
    let output = command("unpack", &path, &["--clear-env", "--file", &given]);
    let shown = stdout(output, 0);
    assert!(
        shown.contains("source       the file that was given\n"),
        "{shown}"
    );
}

#[test]
fn a_library_is_called_as_its_linker_does() {
    let packer = LibraryPacker::honest();
    let path = write("unpack-library", &packer.pack());
    let out = free("unpack-library.out");
    let output = command("unpack", &path, &["-o", text(&out)]);
    assert_eq!(output.stderr, b"");
    let shown = stdout(output, 0);
    for line in [
        "library      loaded at 0x7ffff7ffc000, its DT_INIT was called at 0x7ffff7ffe000",
        "verdict      confirmed, the library starts at 0x7ffff7ffd000",
        "outcome      the initialization of the library returned to the dynamic linker",
        "entry        0x0",
        "init         0x1000",
        "header       the original one",
    ] {
        assert!(shown.lines().any(|shown| shown == line), "{line}: {shown}");
    }
    let rebuilt = fs::read(&out).expect("it was written");
    assert_eq!(rebuilt, library(&packer.code));

    // The analyst can say something else, and it has to be possible.
    let output = command("unpack", &path, &["--as", "program", "--format", "json"]);
    let report = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(json(&report)["library"].is_null(), "{report}");
    let path = write("unpack-no-library", &packed());
    let line = complaint(&command("unpack", &path, &["--as", "library"]), 6);
    assert!(line.contains("cannot start as a library: it has no DT_INIT"));
    let both = ["--as", "library", "--raw"];
    assert_eq!(command("unpack", &path, &both).status.code(), Some(2));
}

#[test]
fn a_linker_without_a_program_gives_no_file() {
    let mut packer = Packer::honest();
    packer.entry += 1;
    let path = write("unpack-unclear", &packer.pack());
    let out = free("unpack-unclear.out");
    let output = command("unpack", &path, &["--clear-env", "-o", text(&out)]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("the stack does not lead to a dynamic program"));
    let shown = stdout(output, 8);
    assert!(
        shown.contains("for a program that was not recognized\n"),
        "{shown}"
    );
    assert!(!out.exists());
}

#[test]
fn a_verdict_without_enough_evidence_is_shown_and_gives_no_file() {
    let mut packer = LibraryPacker::honest();
    packer.arguments = false;
    let path = write("unpack-doubt", &packer.pack());
    let out = free("unpack-doubt.out");
    let output = command("unpack", &path, &["-o", text(&out)]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("no entry point is confirmed"), "{errors}");
    let shown = stdout(output, 8);
    let verdict =
        "\nverdict      inconclusive, 0x7ffff7ffd000 is the best candidate\n             ";
    assert!(shown.contains(verdict), "{shown}");
    assert!(
        shown.contains("\ncandidates\n  1  0x7ffff7ffd000, layer 1 "),
        "{shown}"
    );
    assert!(!shown.contains("\nrebuilt "), "{shown}");
    assert!(!out.exists());
}

#[test]
fn a_library_with_headers_that_contradict_each_other_gives_no_file() {
    let mut packer = LibraryPacker::honest();
    packer
        .headers
        .extend(crate::library_packer::headers(b"\x31\xc0\xc3"));
    let path = write("unpack-torn", &packer.pack());
    let out = free("unpack-torn.out");
    let report = free("unpack-torn.json");
    let arguments = ["-o", text(&out), "--report", text(&report)];
    stdout(command("unpack", &path, &arguments), 8);
    assert!(!out.exists());
    let written = json(&fs::read_to_string(&report).expect("it was written"));
    assert_eq!(written["verdict"]["kind"], "inconclusive");
    assert!(written["file"].is_null());

    // Also if the analyst says where it starts.
    let arguments = ["--oep", "0x7ffff7ffd000", "-o", text(&out)];
    let output = command("unpack", &path, &arguments);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("several different ELF headers"), "{errors}");
    let shown = String::from_utf8(output.stdout).expect("UTF-8");
    assert!(shown.contains("verdict      chosen, the library starts at 0x7ffff7ffd000"));
    assert!(!out.exists());
}

#[test]
fn a_library_that_lacks_its_headers_has_a_start_and_no_file() {
    let mut packer = LibraryPacker::honest();
    packer.headers.fill(0);
    let path = write("unpack-headless", &packer.pack());
    let output = command("unpack", &path, &["--oep", "0x7ffff7ffd000"]);
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(errors.contains("no ELF header"), "{errors}");
    assert_eq!(output.status.code(), Some(5));
}

#[test]
fn why_an_analysis_ended_is_explained() {
    // lea rax, [rip + 16]; mov word [rax], 0xfeeb; jmp rax: an endless loop.
    let settles = b"\x48\x8d\x05\x10\0\0\0\x66\xc7\0\xeb\xfe\xff\xe0\
        \0\0\0\0\0\0\0\0\0\0\0\0";
    let path = write("unpack-settles", settles);
    let output = command("unpack", &path, &["--raw", "--lookahead", "1000"]);
    let shown = String::from_utf8(output.stdout).expect("UTF-8");
    let line = "\noutcome      it did nothing new for as long as --lookahead says\n";
    assert!(shown.contains(line), "{shown}");

    // It copies itself 64 bytes ahead and goes there, without end.
    let layers = b"\x48\x8d\x35\xf9\xff\xff\xff\x48\x8d\x7e\x40\x48\x89\xfb\xb9\x40\0\0\0\
        \xf3\xa4\xff\xe3";
    let path = write("unpack-layers", layers);
    let output = command("unpack", &path, &["--raw"]);
    let shown = String::from_utf8(output.stdout).expect("UTF-8");
    let line = "\noutcome      it wrote and executed too many layers of code\n";
    assert!(shown.contains(line), "{shown}");
}
