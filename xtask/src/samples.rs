/*
 * @file samples.rs
 * @brief The packed samples that `samples/build.sh` makes.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.4.0
 * @copyright Apache-2.0
 */

//! @brief The packed samples that `samples/build.sh` makes.
//!
//! Their names say what they are: the program, the release of UPX, the method of
//! compression and what was edited afterwards.

/// @brief A packed sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sample {
    /// @brief Its file name.
    pub name: String,
    /// @brief `packed`, `tampered` or `evasive`.
    pub state: String,
    /// @brief File name of the program before it was packed. `None` for UPX
    /// itself, which is distributed packed.
    pub original: Option<String>,
    /// @brief Version of UPX.
    pub version: String,
    /// @brief `static`, `static-pie`, `dynamic` or `library`.
    pub kind: &'static str,
    /// @brief The method of compression in the name, or `default`. It is
    /// `itself` for UPX.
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
}

/// @brief Recognizes a packed sample.
///
/// @param line A line of the manifest: name, state and explanation.
///
/// @return The sample, or `None` if it is not packed or was not kept.
pub fn packed(line: &str) -> Option<Sample> {
    let mut fields = line.split_whitespace();
    let (name, state) = (fields.next()?, fields.next()?);
    if !matches!(state, "packed" | "tampered" | "evasive") {
        return None;
    }
    if let Some(version) = name.strip_prefix("upx-") {
        return Some(Sample {
            name: name.to_owned(),
            state: state.to_owned(),
            original: None,
            version: version.to_owned(),
            kind: "static",
            method: "itself".to_owned(),
            edit: None,
        });
    }
    let (original, packer) = name.split_once(".upx-")?;
    let kind = if original.starts_with("library") {
        "library"
    } else if original.contains("-dynamic") {
        "dynamic"
    } else if original.contains("-pie") {
        "static-pie"
    } else {
        "static"
    };
    let version: String = packer
        .chars()
        .take_while(|letter| letter.is_ascii_digit() || *letter == '.')
        .collect();
    let version = version.trim_end_matches('.');
    // A method after a dash, and an edit after a dot. Both can be missing.
    let rest = packer.get(version.len()..)?;
    let (method, edit) = match rest.split_once('.') {
        Some((method, edit)) => (method, Some(edit.to_owned())),
        None => (rest, None),
    };
    Some(Sample {
        name: name.to_owned(),
        state: state.to_owned(),
        original: Some(original.to_owned()),
        version: version.to_owned(),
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
}
