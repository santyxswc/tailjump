/*
 * @file schema.rs
 * @brief Checks the reports and the traces against their published schemas.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.5.0
 * @copyright Apache-2.0
 */

//! @brief Checks the reports and the traces against their published schemas.
//!
//! The checker knows the part of JSON Schema that `docs/schema` uses, and it
//! fails with a keyword that it does not know. It is more strict than the
//! standard in one thing: a property without a description is an error. In this
//! way a field that is added to a report has to be added to its schema.

use std::path::Path;

use serde_json::{Map, Value};

use crate::library_packer::LibraryPacker;
use crate::observing::{free, shellcode, text};
use crate::packer::Packer;
use crate::support::{command, json, program, program_with, stdout, tailjump, write};

/// @brief A schema of the repository.
struct Schema(Value);

impl Schema {
    /// @brief Reads one.
    ///
    /// @param name Its name, without the version.
    ///
    /// @return The schema.
    fn open(name: &str) -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let path = root.join(format!("../../docs/schema/{name}-1.schema.json"));
        let contents = std::fs::read_to_string(path).expect("it is in the repository");
        Self(serde_json::from_str(&contents).expect("it is JSON"))
    }

    /// @brief Checks a value.
    ///
    /// @param value The value.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(String)` What is wrong with it.
    fn check(&self, value: &Value) -> Result<(), String> {
        self.apply(&self.0, value, "$")
    }

    /// @brief Checks a value against a part of the schema.
    ///
    /// @param schema The part.
    ///
    /// @param value The value.
    ///
    /// @param place Where it is, for the message.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(String)` What is wrong with it.
    fn apply(&self, schema: &Value, value: &Value, place: &str) -> Result<(), String> {
        let schema = schema.as_object().expect("a schema is an object");
        let object = value.as_object();
        for (keyword, rule) in schema {
            let good = match keyword.as_str() {
                "$schema" | "$id" | "$defs" | "title" | "description" => true,
                // With `properties`.
                "additionalProperties" => object.is_some(),
                "type" => match rule {
                    Value::Array(names) => names.iter().any(|name| is(value, name)),
                    name => is(value, name),
                },
                "const" => rule == value,
                "enum" => rule.as_array().expect("a list").contains(value),
                "minimum" => value.as_i64() >= rule.as_i64(),
                "maximum" => value.as_i64() <= rule.as_i64(),
                "pattern" => value.as_str().is_some_and(|text| matches(text, rule)),
                "$ref" => {
                    let pointer = rule.as_str().and_then(|text| text.strip_prefix('#'));
                    let part = self.0.pointer(pointer.expect("local")).expect("it exists");
                    self.apply(part, value, place)?;
                    true
                }
                "oneOf" => {
                    let options = rule.as_array().expect("a list");
                    let results = options.iter().map(|one| self.apply(one, value, place));
                    let errors: Vec<_> = results.filter_map(Result::err).collect();
                    if errors.len() + 1 != options.len() {
                        return Err(format!("{place}: not one of the options: {errors:#?}"));
                    }
                    true
                }
                "items" => {
                    let items = value.as_array().ok_or(format!("{place}: not a list"))?;
                    for (index, item) in items.iter().enumerate() {
                        self.apply(rule, item, &format!("{place}[{index}]"))?;
                    }
                    true
                }
                "required" => {
                    let names = rule.as_array().expect("a list").iter();
                    let mut names = names.map(|name| name.as_str().expect("a name"));
                    object.is_some_and(|object| names.all(|name| object.contains_key(name)))
                }
                "properties" => {
                    self.properties(rule, object, place)?;
                    true
                }
                _ => panic!("the checker does not know {keyword}"),
            };
            if !good {
                return Err(format!("{place}: {keyword} {rule}, and it is {value}"));
            }
        }
        if let (Some(rule), Some(object)) = (schema.get("additionalProperties"), object) {
            for (name, value) in object {
                self.apply(rule, value, &format!("{place}.{name}"))?;
            }
        }
        Ok(())
    }

    /// @brief Checks the properties of an object.
    ///
    /// @param rules The schema of each one.
    ///
    /// @param object The object.
    ///
    /// @param place Where it is.
    ///
    /// @return Nothing.
    ///
    /// @retval `Err(String)` What is wrong, or which one has no description.
    fn properties(
        &self,
        rules: &Value,
        object: Option<&Map<String, Value>>,
        place: &str,
    ) -> Result<(), String> {
        for (name, value) in object.ok_or(format!("{place}: not an object"))? {
            let place = format!("{place}.{name}");
            let rule = rules.get(name).ok_or(format!("{place} is not in it"))?;
            self.apply(rule, value, &place)?;
        }
        Ok(())
    }
}

/// @brief Tells whether a value has a type.
///
/// @param value The value.
///
/// @param name The name of the type in JSON Schema.
///
/// @return The answer.
fn is(value: &Value, name: &Value) -> bool {
    match name.as_str().expect("a name") {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        other => panic!("the checker does not know the type {other}"),
    }
}

/// @brief Tells whether a text matches one of the patterns that the schemas use.
///
/// @param text The text.
///
/// @param pattern The pattern.
///
/// @return The answer.
fn matches(text: &str, pattern: &Value) -> bool {
    let digits = |text: &str| {
        let digit = |byte: u8| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
        !text.is_empty() && text.bytes().all(digit)
    };
    match pattern.as_str().expect("a text") {
        "^0x[0-9a-f]+$" => text.strip_prefix("0x").is_some_and(digits),
        "^[0-9a-f]{64}$" => text.len() == 64 && digits(text),
        "^([0-9a-f]{2})+$" => text.len().is_multiple_of(2) && digits(text),
        other => panic!("the checker does not know {other}"),
    }
}

#[test]
fn the_checker_finds_what_is_wrong() {
    let schema = Schema::open("trace");
    let good = serde_json::json!({ "type": "unmap", "start": "0x0", "end": "0x1000" });
    schema.check(&good).expect("it is good");
    for (name, value) in [
        ("start", Value::Null),
        ("start", "1000".into()),
        ("start", "0xZ".into()),
        ("type", "other".into()),
        ("more", 1.into()),
    ] {
        let mut bad = good.clone();
        bad[name] = value;
        assert!(schema.check(&bad).is_err(), "{bad}");
    }
    let mut bad = good;
    bad.as_object_mut().expect("an object").remove("end");
    assert!(schema.check(&bad).is_err());
}

#[test]
fn the_reports_follow_their_schemas() {
    let run = Schema::open("run");
    let unpack = Schema::open("unpack");
    // mov eax, 39; syscall; mov eax, 2; mov edi, 0x400180; syscall; cpuid
    let mut asking =
        b"\xb8\x27\0\0\0\x0f\x05\xb8\x02\0\0\0\xbf\x80\x01\x40\0\x0f\x05\x0f\xa2".to_vec();
    asking.resize(0x80, 0);
    asking.extend(b"/etc/\x1b\0");
    let mut wrong = Packer::honest();
    wrong.entry += 1;
    let programs = [
        ("hello", program(None), &[][..]),
        ("asking", program_with(&asking, 0x200), &[]),
        (
            "strict",
            program_with(&asking, 0x200),
            &["--strict-syscalls"],
        ),
        ("crash", program_with(b"\xf4", 0x200), &[]),
        (
            "loop",
            program_with(b"\xeb\xfe", 0x200),
            &["--max-instructions", "9"],
        ),
        ("shell", shellcode(), &["--raw"]),
        ("packed", crate::unpack::packed(), &[]),
        ("library", LibraryPacker::honest().pack(), &[]),
        ("dynamic", Packer::honest().pack(), &["--clear-env"]),
        ("unclear", wrong.pack(), &["--clear-env"]),
    ];
    for (name, file, options) in programs {
        let path = write(format!("schema-{name}"), &file);
        for (command_name, schema) in [("run", &run), ("unpack", &unpack)] {
            let trace = free(&format!("schema-{name}.{command_name}.trace"));
            let coverage = free(&format!("schema-{name}.{command_name}.cov"));
            let more = ["--trace", text(&trace), "--cov", text(&coverage)];
            for more in [&[][..], &more] {
                let all = [options, &["--format", "json"], more].concat();
                let output = command(command_name, &path, &all);
                let report = json(&String::from_utf8(output.stdout).expect("UTF-8"));
                if let Err(error) = schema.check(&report) {
                    panic!("{command_name} {name}: {error}");
                }
                assert_eq!(report["trace"].is_null(), more.is_empty());
            }
        }
    }
}

#[test]
fn the_diagnosis_of_the_machine_follows_its_schema() {
    let output = tailjump().args(["doctor", "--json"]).output();
    let diagnosis = json(&stdout(output.expect("the program starts"), 0));
    assert_eq!(Schema::open("doctor").check(&diagnosis), Ok(()));
}

#[test]
fn every_record_of_a_trace_follows_the_schema() {
    let schema = Schema::open("trace");
    let golden = include_str!("../../../tailjump-trace/tests/suite/every_record.jsonl");
    let path = write("schema-trace", &shellcode());
    let cut = free("schema-trace.cut");
    let whole = free("schema-trace.whole");
    let loops = write("schema-loop", b"\xeb\xfe");
    let detail = ["--raw", "--trace-detail", "instructions", "--trace"];
    let arguments = [&detail[..], &[text(&whole)]].concat();
    stdout(command("run", &path, &arguments), 0);
    let limits = ["--max-trace", "65536", "--max-instructions", "5000"];
    let arguments = [&detail[..], &[text(&cut)], &limits].concat();
    stdout(command("run", &loops, &arguments), 5);
    let read = |path| std::fs::read_to_string(path).expect("it was written");
    let mut kinds = std::collections::BTreeSet::new();
    for line in [golden, &read(&whole), &read(&cut)].concat().lines() {
        let record: Value = serde_json::from_str(line).expect("JSON");
        if let Err(error) = schema.check(&record) {
            panic!("{line}: {error}");
        }
        kinds.insert(record["type"].to_string());
    }
    // Every kind of record was seen.
    let options = schema.0["oneOf"].as_array().expect("a list");
    assert_eq!(kinds.len(), options.len(), "{kinds:?}");
}
