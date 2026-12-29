/*
 * @file main.rs
 * @brief Command line of toypack.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief Command line of toypack.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

use toypack::{Options, Stubs, pack};

/// @brief Text printed when the arguments are wrong.
const USAGE: &str = "usage: toypack [options] PROGRAM PACKED

Packs a static ELF program, to test an unpacker. PACKED must not exist.

  --stubs DIR     where layer.bin and loader.bin are; samples/out/toypack
  --layers N      encrypted layers, from 1 to 3; 1
  --separate      start each layer in a page of its own
  --decoy         generate a function and call it before anything else
  --lie WHAT      make the last layer look like the program: header, auxv, stack
                  or code. It can be repeated, and needs two layers
  --farewell      run more generated code once the program is complete. The lies
                  are then about it, and one layer is enough
  --wipe-header   start the program without its file header in memory
  --keep-auxv     do not correct AT_ENTRY for the program
  --no-page-size  erase AT_PAGESZ before the program starts
  --move-stack    start the program with a copy of its stack, somewhere else
  --split         write the program from two layers";

/// @brief Reads the arguments and packs.
///
/// @param arguments The arguments, without the name of the program.
///
/// @return Nothing.
///
/// @retval `Err(String)` The arguments are wrong, or the program is not packed.
fn run(arguments: &[String]) -> Result<(), String> {
    let mut options = Options::default();
    let mut stubs = "samples/out/toypack";
    let mut files = Vec::new();
    let mut rest = arguments.iter().map(String::as_str);
    while let Some(argument) = rest.next() {
        let mut value = || {
            rest.next()
                .ok_or_else(|| format!("{argument} needs a value"))
        };
        match argument {
            "--stubs" => stubs = value()?,
            "--layers" => {
                options.layers = value()?.parse().map_err(|_| "--layers needs a number")?;
            }
            "--separate" => options.separate = true,
            "--decoy" => options.decoy = true,
            "--wipe-header" => options.wipe_header = true,
            "--keep-auxv" => options.keep_auxv = true,
            "--farewell" => options.farewell = true,
            "--no-page-size" => options.no_page_size = true,
            "--move-stack" => options.move_stack = true,
            "--split" => options.split = true,
            "--lie" => match value()? {
                "header" => options.lies.header = true,
                "auxv" => options.lies.auxv = true,
                "stack" => options.lies.stack = true,
                "code" => options.lies.code = true,
                other => return Err(format!("there is no lie about {other}")),
            },
            option if option.starts_with('-') => return Err(USAGE.to_owned()),
            file => files.push(file),
        }
    }
    let [program, packed] = files[..] else {
        return Err(USAGE.to_owned());
    };
    let read = |path: &Path| fs::read(path).map_err(|error| format!("{}: {error}", path.display()));
    let directory = Path::new(stubs);
    let stubs = Stubs {
        layer: read(&directory.join("layer.bin"))?,
        loader: read(&directory.join("loader.bin"))?,
    };
    let file = read(Path::new(program))?;
    let contents = pack(&stubs, &file, &options).map_err(|error| format!("{program}: {error}"))?;
    let mut output = OpenOptions::new();
    output.write(true).create_new(true);
    // The packed program can be executed where files have that permission.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut output, 0o755);
    let written = output
        .open(packed)
        .and_then(|mut file| file.write_all(&contents));
    written.map_err(|error| format!("{packed}: {error}"))
}

/// @brief Runs the command.
///
/// @return 0, or 1 if it failed.
fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("toypack: {message}");
            ExitCode::FAILURE
        }
    }
}
