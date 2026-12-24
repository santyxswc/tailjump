/*
 * @file items.rs
 * @brief Checks the doc comments of the items of a Rust file.
 * @author Santiago Caicedo
 * @date 2026-12-24
 * @since 0.1.0
 * @copyright Apache-2.0
 */

//! @brief Checks the doc comments of the items of a Rust file.

use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{
    Attribute, Block, Field, File, FnArg, ForeignItem, Ident, ImplItem, Item, Meta, Pat,
    ReturnType, Signature, Token, TraitItem, Type, Variant, Visibility,
};

use super::Problem;
use super::comment::{Comment, Tag};

/// @brief Checks every item of a file.
///
/// @param file The file.
///
/// @param test Whether the whole file is only compiled for tests.
///
/// @return The problems.
pub fn check(file: &File, test: bool) -> Vec<Problem> {
    let mut checker = Checker {
        problems: Vec::new(),
        scope: Scope {
            test: test || is_test(&file.attrs),
            ..Scope::default()
        },
    };
    if let Some(comment) = Comment::new(&file.attrs) {
        checker.problems.extend(comment.check());
    }
    checker.visit_file(file);
    checker.problems
}

/// @brief Tells whether an item is visible outside its module.
///
/// @param visibility Visibility of the item.
///
/// @return `true` for `pub` and for every `pub(...)`.
pub fn is_visible(visibility: &Visibility) -> bool {
    !matches!(visibility, Visibility::Inherited)
}

/// @brief Tells whether an item is a test or is only compiled for tests.
///
/// @param attributes Attributes of the item.
///
/// @return Whether there is a `#[test]`, or a `#[cfg]` that requires `test`.
pub fn is_test(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let path = attribute.path();
        if path.is_ident("cfg") {
            attribute
                .parse_args::<Meta>()
                .is_ok_and(|predicate| requires_test(&predicate))
        } else {
            path.segments
                .last()
                .is_some_and(|segment| segment.ident == "test")
        }
    })
}

/// @brief Tells whether a `cfg` predicate can only hold in a test build.
///
/// @param predicate The predicate.
///
/// @return Whether it is `test`, or an `all` that contains it.
fn requires_test(predicate: &Meta) -> bool {
    match predicate {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|predicates| predicates.iter().any(requires_test)),
        _ => false,
    }
}

/// @brief What contains an item, as far as the rules depend on it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Parent {
    /// @brief Nothing that matters: a module, or an item that is not visible.
    #[default]
    Other,
    /// @brief A visible enum, struct, union or trait.
    Visible,
    /// @brief A variant of a visible enum, whose fields are as visible.
    VisibleVariant,
    /// @brief An implementation of a trait.
    TraitImpl,
}

/// @brief What surrounds the item that is being visited.
#[derive(Debug, Clone, Copy, Default)]
struct Scope {
    /// @brief It is only compiled for tests.
    test: bool,
    /// @brief It is inside the body of a function, where nothing can name it.
    body: bool,
    /// @brief What contains it.
    parent: Parent,
}

/// @brief The parts of an item that the rules look at.
struct Described<'a> {
    /// @brief What kind of item it is, for the messages.
    kind: &'static str,
    /// @brief Its attributes.
    attributes: &'a [Attribute],
    /// @brief Its name, if it has one.
    name: Option<&'a Ident>,
    /// @brief Whether it is visible outside its module.
    visible: bool,
    /// @brief Its signature, if it is a function.
    signature: Option<&'a Signature>,
}

/// @brief Walks a file and collects the problems.
struct Checker {
    /// @brief The problems found so far.
    problems: Vec<Problem>,
    /// @brief What surrounds the current item.
    scope: Scope,
}

impl Checker {
    /// @brief Applies the rules to one item.
    ///
    /// @param item The item.
    fn check(&mut self, item: &Described) {
        let test = self.scope.test || is_test(item.attributes);
        let name = item.name.map_or_default(ToString::to_string);
        let line = item.name.map_or(1, |name| name.span().start().line);
        let Some(comment) = Comment::new(item.attributes) else {
            if item.visible && !test && !self.scope.body {
                self.problems.push(Problem::new(
                    line,
                    format!("{} `{name}` has no doc comment", item.kind),
                ));
            }
            return;
        };
        self.problems.extend(comment.check());
        if let Some(signature) = item.signature
            && !test
        {
            let tags = comment.tags();
            check_parameters(signature, &tags, line, &mut self.problems);
            check_result(
                signature,
                &tags,
                line,
                self.scope.parent == Parent::TraitImpl,
                &mut self.problems,
            );
        }
    }

    /// @brief Visits something in a scope and returns to the current one.
    ///
    /// @param scope The scope.
    ///
    /// @param visit Visits it.
    fn within(&mut self, scope: Scope, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.scope, scope);
        visit(self);
        self.scope = outer;
    }
}

/// @brief Describes an item of a module.
///
/// @param item The item.
///
/// @return `None` for syntax that the parser does not interpret.
fn describe(item: &Item) -> Option<Described<'_>> {
    let mut signature = None;
    let (kind, attributes, name, visibility) = match item {
        Item::Const(item) => ("constant", &item.attrs, &item.ident, &item.vis),
        Item::Enum(item) => ("enum", &item.attrs, &item.ident, &item.vis),
        Item::Fn(item) => {
            signature = Some(&item.sig);
            ("function", &item.attrs, &item.sig.ident, &item.vis)
        }
        Item::Mod(item) => ("module", &item.attrs, &item.ident, &item.vis),
        Item::Static(item) => ("static", &item.attrs, &item.ident, &item.vis),
        Item::Struct(item) => ("struct", &item.attrs, &item.ident, &item.vis),
        Item::Trait(item) => ("trait", &item.attrs, &item.ident, &item.vis),
        Item::TraitAlias(item) => ("trait alias", &item.attrs, &item.ident, &item.vis),
        Item::Type(item) => ("type", &item.attrs, &item.ident, &item.vis),
        Item::Union(item) => ("union", &item.attrs, &item.ident, &item.vis),
        Item::Macro(item) => {
            return Some(Described {
                kind: "macro",
                attributes: &item.attrs,
                name: item.ident.as_ref(),
                visible: item
                    .attrs
                    .iter()
                    .any(|attribute| attribute.path().is_ident("macro_export")),
                signature: None,
            });
        }
        // These need no documentation. If they have it, its form is checked.
        Item::ExternCrate(item) => return Some(unnamed(&item.attrs)),
        Item::ForeignMod(item) => return Some(unnamed(&item.attrs)),
        Item::Impl(item) => return Some(unnamed(&item.attrs)),
        Item::Use(item) => return Some(unnamed(&item.attrs)),
        _ => return None,
    };
    // The documentation of `mod name;` can be in the other file. The module
    // `modules` looks for it there.
    let elsewhere = matches!(item, Item::Mod(module) if module.content.is_none());
    Some(Described {
        kind,
        attributes,
        name: Some(name),
        visible: is_visible(visibility) && !elsewhere,
        signature,
    })
}

/// @brief Describes an item that needs no documentation.
///
/// @param attributes Its attributes.
///
/// @return The description.
fn unnamed(attributes: &[Attribute]) -> Described<'_> {
    Described {
        kind: "item",
        attributes,
        name: None,
        visible: false,
        signature: None,
    }
}

impl<'ast> Visit<'ast> for Checker {
    /// @brief Checks an item and what it contains.
    ///
    /// @param item The item.
    fn visit_item(&mut self, item: &'ast Item) {
        let mut scope = Scope {
            parent: Parent::Other,
            ..self.scope
        };
        if let Some(described) = describe(item) {
            self.check(&described);
            if described.visible {
                scope.parent = Parent::Visible;
            } else if matches!(item, Item::Impl(item) if item.trait_.is_some()) {
                scope.parent = Parent::TraitImpl;
            }
            scope.test |= is_test(described.attributes);
        }
        self.within(scope, |checker| visit::visit_item(checker, item));
    }

    /// @brief Checks an item of an `impl` block.
    ///
    /// @param item The item.
    fn visit_impl_item(&mut self, item: &'ast ImplItem) {
        let (kind, attributes, name, visibility, signature) = match item {
            ImplItem::Const(item) => ("constant", &item.attrs, &item.ident, &item.vis, None),
            ImplItem::Fn(item) => (
                "method",
                &item.attrs,
                &item.sig.ident,
                &item.vis,
                Some(&item.sig),
            ),
            ImplItem::Type(item) => ("type", &item.attrs, &item.ident, &item.vis, None),
            _ => return,
        };
        self.check(&Described {
            kind,
            attributes,
            name: Some(name),
            visible: is_visible(visibility),
            signature,
        });
        let scope = Scope {
            test: self.scope.test || is_test(attributes),
            ..self.scope
        };
        self.within(scope, |checker| visit::visit_impl_item(checker, item));
    }

    /// @brief Checks an item of a trait, which is as visible as the trait.
    ///
    /// @param item The item.
    fn visit_trait_item(&mut self, item: &'ast TraitItem) {
        let (kind, attributes, name, signature) = match item {
            TraitItem::Const(item) => ("constant", &item.attrs, &item.ident, None),
            TraitItem::Fn(item) => ("method", &item.attrs, &item.sig.ident, Some(&item.sig)),
            TraitItem::Type(item) => ("type", &item.attrs, &item.ident, None),
            _ => return,
        };
        self.check(&Described {
            kind,
            attributes,
            name: Some(name),
            visible: self.scope.parent == Parent::Visible,
            signature,
        });
        visit::visit_trait_item(self, item);
    }

    /// @brief Checks an item of an `extern` block.
    ///
    /// @param item The item.
    fn visit_foreign_item(&mut self, item: &'ast ForeignItem) {
        let (kind, attributes, name, visibility, signature) = match item {
            ForeignItem::Fn(item) => (
                "function",
                &item.attrs,
                &item.sig.ident,
                &item.vis,
                Some(&item.sig),
            ),
            ForeignItem::Static(item) => ("static", &item.attrs, &item.ident, &item.vis, None),
            ForeignItem::Type(item) => ("type", &item.attrs, &item.ident, &item.vis, None),
            _ => return,
        };
        self.check(&Described {
            kind,
            attributes,
            name: Some(name),
            visible: is_visible(visibility),
            signature,
        });
    }

    /// @brief Checks a variant, which is as visible as its enum.
    ///
    /// @param variant The variant.
    fn visit_variant(&mut self, variant: &'ast Variant) {
        let visible = self.scope.parent == Parent::Visible;
        self.check(&Described {
            kind: "variant",
            attributes: &variant.attrs,
            name: Some(&variant.ident),
            visible,
            signature: None,
        });
        let scope = Scope {
            parent: if visible {
                Parent::VisibleVariant
            } else {
                Parent::Other
            },
            ..self.scope
        };
        self.within(scope, |checker| visit::visit_variant(checker, variant));
    }

    /// @brief Checks a field. Those without a name need no documentation, as
    /// with the lint of the compiler.
    ///
    /// @param field The field.
    fn visit_field(&mut self, field: &'ast Field) {
        self.check(&Described {
            kind: "field",
            attributes: &field.attrs,
            name: field.ident.as_ref(),
            visible: field.ident.is_some()
                && match self.scope.parent {
                    Parent::Visible => is_visible(&field.vis),
                    Parent::VisibleVariant => true,
                    Parent::Other | Parent::TraitImpl => false,
                },
            signature: None,
        });
        visit::visit_field(self, field);
    }

    /// @brief Visits the items inside a block of code.
    ///
    /// @param block The block.
    fn visit_block(&mut self, block: &'ast Block) {
        let scope = Scope {
            body: true,
            ..self.scope
        };
        self.within(scope, |checker| visit::visit_block(checker, block));
    }
}

/// @brief Compares the `@param` tags with the parameters.
///
/// @param signature Signature of the function.
///
/// @param tags Tags of its doc comment.
///
/// @param line Line of its name, where a missing tag is reported.
///
/// @param problems Receives the problems.
fn check_parameters(signature: &Signature, tags: &[Tag], line: usize, problems: &mut Vec<Problem>) {
    let mut expected = Vec::new();
    // A pattern has no name to compare, so each one allows a tag of any name.
    let mut patterns = 0;
    for input in &signature.inputs {
        if let FnArg::Typed(input) = input {
            match &*input.pat {
                Pat::Ident(pattern) if pattern.subpat.is_none() => {
                    expected.push(pattern.ident.unraw().to_string());
                }
                _ => patterns += 1,
            }
        }
    }

    let mut documented: Vec<&str> = Vec::new();
    let mut last = 0;
    for tag in tags.iter().filter(|tag| tag.name == "param") {
        let (name, description) = tag.parameter();
        let position = expected.iter().position(|expected| expected == name);
        let message = if documented.contains(&name) {
            Some(format!("`@param {name}` is repeated"))
        } else if let Some(position) = position {
            let ordered = position >= last;
            last = last.max(position);
            (!ordered).then(|| format!("`@param {name}` is not in the order of the parameters"))
        } else if patterns > 0 {
            patterns -= 1;
            None
        } else {
            Some(format!("`@param {name}` names no parameter"))
        };
        let message = message.or_else(|| {
            description
                .is_empty()
                .then(|| format!("`@param {name}` has no description"))
        });
        problems.extend(message.map(|message| Problem::new(tag.line, message)));
        documented.push(name);
    }

    for name in &expected {
        if !documented.contains(&name.as_str()) {
            problems.push(Problem::new(
                line,
                format!("`{}` has no `@param {name}`", signature.ident),
            ));
        }
    }
}

/// @brief Compares `@return` and `@retval` with the type that is returned.
///
/// @param signature Signature of the function.
///
/// @param tags Tags of its doc comment.
///
/// @param line Line of its name, where a missing tag is reported.
///
/// @param trait_impl Whether the function implements a method of a trait. The
/// error cases are then documented in the trait.
///
/// @param problems Receives the problems.
fn check_result(
    signature: &Signature,
    tags: &[Tag],
    line: usize,
    trait_impl: bool,
    problems: &mut Vec<Problem>,
) {
    let (returns, result) = match &signature.output {
        ReturnType::Default => (false, false),
        ReturnType::Type(_, output) => match &**output {
            Type::Tuple(tuple) => (!tuple.elems.is_empty(), false),
            // A function that never returns has nothing to describe.
            Type::Never(_) => (false, false),
            Type::Path(path) => (
                true,
                path.path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "Result"),
            ),
            _ => (true, false),
        },
    };
    let has = |name: &str| tags.iter().any(|tag| tag.name == name);
    if returns && !has("return") {
        problems.push(Problem::new(
            line,
            format!("`{}` has no `@return`", signature.ident),
        ));
    }
    if result && !trait_impl && !has("retval") {
        problems.push(Problem::new(
            line,
            format!(
                "`{}` returns a Result and has no `@retval`",
                signature.ident
            ),
        ));
    }
    for tag in tags {
        if tag.name == "return" && tag.text.is_empty() {
            problems.push(Problem::new(tag.line, "`@return` has no text"));
        }
        if tag.name == "retval" && !starts_with_code(&tag.text) {
            problems.push(Problem::new(
                tag.line,
                "`@retval` does not start with an expression in backticks",
            ));
        }
    }
}

/// @brief Tells whether a text starts with inline code.
///
/// @param text The text.
///
/// @return Whether there is something between two backticks at the start.
fn starts_with_code(text: &str) -> bool {
    text.strip_prefix('`')
        .and_then(|rest| rest.split_once('`'))
        .is_some_and(|(code, _)| !code.trim().is_empty())
}
