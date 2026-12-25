---
status: accepted
date: 2026-12-24
---

# Document code with explicit tags inside rustdoc comments

## Context and Problem Statement

The author documents code in every language with the same set of tags, in the style of Doxygen: `@file`, `@brief`, `@param`, `@return` and others. This repository will contain Rust, assembly, C, shell and Python, so one convention for all of them has value. Rust has its own tool, rustdoc, which reads Markdown and knows nothing about tags. Doxygen does not support Rust.

How is the code documented, so that one convention holds across languages and the Rust tools still work?

## Decision Drivers

* A reader should find the same information in the same place in every source file.
* Parameters, returned values and error cases should be complete, and a program should be able to check it.
* The generated documentation must build without warnings, and its links must be verified.
* Examples must be compiled and executed, or they become wrong.
* Information that is stored elsewhere should not be copied into each file.

## Considered Options

1. Tags inside rustdoc comments, adapted where rustdoc requires it
2. The usual rustdoc conventions, with headings such as `# Errors` and `# Examples`
3. Doxygen, with a filter that translates Rust

## Decision Outcome

Chosen option: "Tags inside rustdoc comments, adapted where rustdoc requires it".

**Source files** start with an ordinary block comment, which rustdoc ignores. It has `@file`, `@brief`, `@details` when there is something to add, `@author`, `@date` (creation), `@since` (the version in which the file appeared) and `@copyright`.

**Items** use `@brief`, `@param`, `@return`, `@retval`, `@pre`, `@post`, `@note` and `@see` in `///` and `//!` comments. Each tag is its own paragraph, because rustdoc joins consecutive lines into one. The first paragraph is the `@brief`, which rustdoc uses as the summary.

As an illustration of the format:

```rust
/*
 * @file loader.rs
 * @brief Maps the PT_LOAD segments of an ELF image the way the Linux kernel does.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.2.0
 * @copyright Apache-2.0
 */

/// @brief Maps every loadable segment of an image into an address space.
///
/// @param image Parsed image, already validated.
///
/// @param space Address space that receives the mappings.
///
/// @return Entry point and initial program break.
///
/// @retval `Err(LoadError::Overlap)` Two segments overlap.
///
/// @pre `space` has no mappings.
///
/// @see [`AddressSpace::map`]
pub fn load(image: &Image, space: &mut AddressSpace) -> Result<Loaded, LoadError>
```

rustdoc and Rust force these adaptations:

| Usual form | Form used here | Reason |
| --- | --- | --- |
| `@param[in]`, `@param[out]` | `@param`, or `@param\[out\]` when the type does not show the direction | rustdoc reads `[in]` as a link and reports it as unresolved |
| `@throws` | `@retval` with the error variant | Rust has no exceptions |
| `@code` and `@endcode` | A fenced code block | cargo compiles and runs fenced blocks as doctests |
| `@see` with a plain name | `@see` with a rustdoc link | The link is checked when the documentation is built |
| `@version` in each file | Not used | The version lives in the package manifest and in the releases, and a copy in each file would go out of date |

The header goes on code: Rust, assembly, C, shell, Python, Dockerfiles and GitHub workflows, which are programs that run, each with its own comment syntax. Markdown files do not carry it, because they are documentation already. Configuration and data files do not carry it either.

### Consequences

* Good, because one convention covers every language in the repository.
* Good, because a missing parameter or error case can be detected by a program.
* Good, because rustdoc still produces the documentation, checks the links and runs the examples.
* Bad, because the convention is unusual in Rust. Contributors have to learn it, and the tags appear as plain text in the generated pages.
* Bad, because the clippy lint `missing_errors_doc` expects an `# Errors` heading and cannot be used. The project has to write and maintain its own check.
* Bad, because the headers repeat the author and the license in every file.

### Confirmation

A project check, run in CI, will verify that each code file, in every one of those languages, has a complete header, that each public item has a `@brief`, that there is one `@param` per parameter, a `@return` when something is returned and a `@retval` when the function returns a `Result`, and that no direction is written with unescaped brackets. The compiler lint for missing documentation will be denied, rustdoc warnings will be errors, and doctests will run with the other tests.

## Pros and Cons of the Options

### Tags inside rustdoc comments

* Good, because the structure is explicit and uniform.
* Bad, because of the adaptations and the check that has to be written.

### The usual rustdoc conventions

* Good, because every Rust programmer knows them and clippy supports them.
* Bad, because they have no fixed form for parameters or preconditions, so nothing can check that those are complete.
* Bad, because the assembly, C, shell and Python files would need another convention.

### Doxygen with a filter

* Good, because the tags would work as they were designed.
* Bad, because a filter that understands Rust would have to be written, and the result would lack verified links, doctests and publication on docs.rs.

## More Information

* rustdoc lints, including `broken_intra_doc_links`: <https://doc.rust-lang.org/rustdoc/lints.html>
* clippy lint list, `missing_errors_doc`: <https://rust-lang.github.io/rust-clippy/master/index.html#missing_errors_doc>
