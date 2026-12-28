# tailjump-sandbox

Confines the process of [tailjump](https://github.com/santyxswc/tailjump) before it looks at a hostile file.

The emulator has no `unsafe` code. This crate is for the day in which a sample finds an error in it anyway: the process has already given up what the sample would want, and the kernel does not give it back.

* **Files that have no name yet.** `UnnamedFile` makes a new file before the confinement, with `O_TMPFILE`, and gives it its name at the end. It never replaces something that exists, and nothing is left if the process ends before.
* **Landlock.** After `restrict_files` the process can add a file to the directories of those files. It cannot read, change or remove one, or connect to something.
* **Seccomp.** After `restrict_calls` it has the system calls to compute, to write to what is open, and to end. Another one ends it.

```rust,no_run
use std::io::Write;
use std::path::Path;

use tailjump_sandbox::{UnnamedFile, confine};

/// Reads the input, confines the process, and only then looks at it.
fn analyze(input: &Path, output: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let input = std::fs::read(input)?;
    let mut result = UnnamedFile::create(output)?;
    confine([&result])?;
    writeln!(result, "{} bytes", input.len())?;
    result.publish()?;
    Ok(())
}
```

The confinement is for the whole process and lasts until it ends, so it is for programs that do one thing, and not for a library inside of another program. It has to be asked for while there is one thread. The list of system calls is the one that tailjump needs, and is not configurable.

It works in Linux, on x86-64 and arm64. Elsewhere every function says that there is no confinement. [This decision record](https://github.com/santyxswc/tailjump/blob/main/docs/adr/0033-confine-the-process-before-the-analysis.md) has the reasons and the measurements, and [`testing/confined`](https://github.com/santyxswc/tailjump/tree/main/testing/confined) the tests, which try what is forbidden and see the kernel refuse it.
