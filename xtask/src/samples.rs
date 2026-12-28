/*
 * @file samples.rs
 * @brief The samples that `samples/build.sh` makes.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The samples that `samples/build.sh` makes.
//!
//! Their names say what they are: the program, the release of UPX, the method of
//! compression and what was edited afterwards.

/// @brief A sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// @brief Its file name.
    pub name: String,
    /// @brief `packed`, `restubbed`, `tampered` or `evasive`, or `plain`,
    /// `lookalike` or `mistaken` if it is not packed.
    pub state: String,
    /// @brief File name of the program before it was packed. `None` if it is not
    /// packed, and for UPX itself, which is distributed packed.
    pub original: Option<String>,
    /// @brief Version of UPX, or `none`.
    pub version: String,
    /// @brief What was changed in the source of UPX, or `None` if it is a
    /// release.
    pub stub: Option<String>,
    /// @brief `static`, `static-pie`, `dynamic` or `library`.
    pub kind: &'static str,
    /// @brief The method of compression in the name, or `default`. It is
    /// `itself` for UPX, and the state if it is not packed.
    pub method: String,
    /// @brief What was edited after packing it, or `None`.
    pub edit: Option<String>,
}

impl Sample {
    /// @brief Tells whether it starts without an interpreter.
    ///
    /// @return `true` for a static program.
    pub fn is_static(&self) -> bool {
        matches!(self.kind, "static" | "static-pie")
    }

    /// @brief Tells what made the program, from its name.
    ///
    /// @return The language and the C library: `C, musl` is the one of the image
    /// of the samples, and `C, glibc`, `Rust, glibc` and `Go` come from others.
    pub fn toolchain(&self) -> &'static str {
        let name = self.original.as_ref().unwrap_or(&self.name);
        if name.starts_with("hello-go-") {
            "Go"
        } else if name.starts_with("hello-rust-") {
            "Rust, glibc"
        } else if name.contains("-glibc-") {
            "C, glibc"
        } else {
            "C, musl"
        }
    }
}

/// @brief Tells the kind of a program from its name.
///
/// @param name The name before it was packed.
///
/// @return See [`Sample::kind`].
fn kind(name: &str) -> &'static str {
    if name.starts_with("library") {
        "library"
    } else if name.contains("-dynamic") {
        "dynamic"
    } else if name.contains("-pie") {
        "static-pie"
    } else {
        "static"
    }
}

/// @brief Recognizes a program that starts without an interpreter, packed or
/// not.
///
/// @param line A line of the manifest: name, state and explanation.
///
/// @return The sample, or `None` if it needs an interpreter, is a library, or
/// was not kept.
pub fn without_interpreter(line: &str) -> Option<Sample> {
    let mut fields = line.split_whitespace();
    let (name, state) = (fields.next()?, fields.next()?);
    let sample = if matches!(state, "plain" | "lookalike" | "mistaken") {
        Sample {
            name: name.to_owned(),
            state: state.to_owned(),
            original: None,
            version: "none".to_owned(),
            stub: None,
            kind: kind(name),
            method: state.to_owned(),
            edit: None,
        }
    } else {
        packed(line)?
    };
    sample.is_static().then_some(sample)
}

/// @brief Recognizes a packed sample.
///
/// @param line A line of the manifest: name, state and explanation.
///
/// @return The sample, or `None` if it is not packed or was not kept.
pub fn packed(line: &str) -> Option<Sample> {
    let mut fields = line.split_whitespace();
    let (name, state) = (fields.next()?, fields.next()?);
    if !matches!(state, "packed" | "restubbed" | "tampered" | "evasive") {
        return None;
    }
    if let Some(version) = name.strip_prefix("upx-") {
        return Some(Sample {
            name: name.to_owned(),
            state: state.to_owned(),
            original: None,
            version: version.to_owned(),
            stub: None,
            kind: "static",
            method: "itself".to_owned(),
            edit: None,
        });
    }
    let (original, packer) = name.split_once(".upx-")?;
    let kind = kind(original);
    let version: String = packer
        .chars()
        .take_while(|letter| letter.is_ascii_digit() || *letter == '.')
        .collect();
    let version = version.trim_end_matches('.');
    // The change of the stub after a plus sign, a method after a dash, and an edit
    // after a dot. All of them can be missing.
    let rest = packer.get(version.len()..)?;
    let (stub, rest) = match rest.strip_prefix('+') {
        Some(rest) => {
            let (stub, _) = rest.split_once(['-', '.']).unwrap_or((rest, ""));
            (Some(stub.to_owned()), rest.get(stub.len()..)?)
        }
        None => (None, rest),
    };
    let (method, edit) = match rest.split_once('.') {
        Some((method, edit)) => (method, Some(edit.to_owned())),
        None => (rest, None),
    };
    Some(Sample {
        name: name.to_owned(),
        state: state.to_owned(),
        original: Some(original.to_owned()),
        version: version.to_owned(),
        stub,
        kind,
        method: method.strip_prefix('-').unwrap_or("default").to_owned(),
        edit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_recognized_by_their_name() {
        let found = |line| {
            let sample = packed(line)?;
            Some([
                sample.original.unwrap_or_default(),
                sample.version,
                sample.method,
                sample.kind.to_owned(),
                sample.edit.unwrap_or_default(),
            ])
        };
        let owned = |texts: [&str; 5]| Some(texts.map(str::to_owned));
        for (line, expected) in [
            (
                "hello-asm.upx-3.96-best   packed    upx 3.96 best",
                ["hello-asm", "3.96", "best", "static", ""],
            ),
            (
                "hello-static-pie.upx-4.2.4.mark-all tampered mark-all",
                [
                    "hello-static-pie",
                    "4.2.4",
                    "default",
                    "static-pie",
                    "mark-all",
                ],
            ),
            (
                "table-static.upx-5.0.0-lzma.all-edits tampered many",
                ["table-static", "5.0.0", "lzma", "static", "all-edits"],
            ),
            (
                "upx-4.2.4 packed the program of upx",
                ["", "4.2.4", "itself", "static", ""],
            ),
            (
                "library.upx-5.3.1 packed upx",
                ["library", "5.3.1", "default", "library", ""],
            ),
            (
                "hello-dynamic.upx-5.0.0.dilute tampered upx",
                ["hello-dynamic", "5.0.0", "default", "dynamic", "dilute"],
            ),
        ] {
            assert_eq!(found(line), owned(expected), "{line}");
        }
        for line in [
            "hello-asm plain nasm",
            "hello-asm.upx-3.96-nrv2b same equal",
            "hello-asm.upx-3.96 refused reason",
            "",
        ] {
            assert_eq!(found(line), None, "{line}");
        }
    }

    #[test]
    fn what_made_a_sample_is_in_its_name() {
        let found = |line| {
            let sample = packed(line)?;
            let toolchain = sample.toolchain();
            Some((sample.version, sample.stub, sample.method, toolchain))
        };
        for (line, stub, method, toolchain) in [
            (
                "hello-static.upx-5.3.1+marks restubbed x",
                Some("marks"),
                "default",
                "C, musl",
            ),
            (
                "hello-go-static.upx-5.3.1+all-lzma restubbed x",
                Some("all"),
                "lzma",
                "Go",
            ),
            (
                "hello-rust-dynamic.upx-5.3.1-lzma packed x",
                None,
                "lzma",
                "Rust, glibc",
            ),
            (
                "table-glibc-static.upx-5.3.1 packed x",
                None,
                "default",
                "C, glibc",
            ),
            (
                "hello-glibc-static-pie.upx-5.3.1 packed x",
                None,
                "default",
                "C, glibc",
            ),
        ] {
            let expected = (
                "5.3.1".to_owned(),
                stub.map(str::to_owned),
                method.to_owned(),
                toolchain,
            );
            assert_eq!(found(line), Some(expected), "{line}");
        }
    }

    #[test]
    fn programs_without_an_interpreter_can_be_plain() {
        let found = |line| {
            let sample = without_interpreter(line)?;
            Some((sample.version, sample.kind, sample.method))
        };
        for (line, version, kind, method) in [
            (
                "bss-static.stripped lookalike strip",
                "none",
                "static",
                "lookalike",
            ),
            ("table-static-pie plain musl", "none", "static-pie", "plain"),
            (
                "hello-asm.upx-3.96-best packed upx",
                "3.96",
                "static",
                "best",
            ),
        ] {
            let expected = (version.to_owned(), kind, method.to_owned());
            assert_eq!(found(line), Some(expected), "{line}");
        }
        for line in [
            "hello-dynamic plain musl",
            "library plain musl",
            "library.upx-5.3.1 packed upx",
            "hello-dynamic-pie.upx-5.0.0 packed upx",
            "hello-asm.upx-3.96-nrv2b same equal",
            "",
        ] {
            assert_eq!(found(line), None, "{line}");
        }
    }
}
