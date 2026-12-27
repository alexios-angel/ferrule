//! Prints the tree in [`crate::syntax`] as KORE text.

use crate::syntax::{File, Module, Pattern, PatternId, Patterns, Sentence, SentenceKind, Sort};
use std::fmt::{self, Display, Formatter, Write};

/// Writes text in quotes, with escapes for everything but printable ASCII.
pub(crate) fn write_string(out: &mut impl Write, text: &str) -> fmt::Result {
    let is_special = |it: char| !matches!(it, ' '..='~') || matches!(it, '"' | '\\');
    out.write_char('"')?;
    // Each piece has at most one special character, at its end.
    for piece in text.split_inclusive(is_special) {
        let plain = piece.trim_end_matches(is_special);
        out.write_str(plain)?;
        match piece[plain.len()..].chars().next() {
            None => {}
            Some('"') => out.write_str("\\\"")?,
            Some('\\') => out.write_str("\\\\")?,
            Some('\n') => out.write_str("\\n")?,
            Some('\r') => out.write_str("\\r")?,
            Some('\t') => out.write_str("\\t")?,
            Some('\u{c}') => out.write_str("\\f")?,
            Some(it @ '\0'..='\u{ff}') => write!(out, "\\x{:02x}", u32::from(it))?,
            Some(it @ '\0'..='\u{ffff}') => write!(out, "\\u{:04x}", u32::from(it))?,
            Some(it) => write!(out, "\\U{:08x}", u32::from(it))?,
        }
    }
    out.write_char('"')
}

/// The text in quotes, as KORE writes it.
pub fn quote(text: &str) -> String {
    let mut result = String::new();
    write_string(&mut result, text).expect("a string takes any text");
    result
}

/// Writes items with commas in between.
fn write_list<T: Display>(f: &mut Formatter, items: impl IntoIterator<Item = T>) -> fmt::Result {
    for (index, item) in items.into_iter().enumerate() {
        let comma = if index > 0 { ", " } else { "" };
        write!(f, "{comma}{item}")?;
    }
    Ok(())
}

impl Display for Sort<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)?;
        if let Some(args) = &self.args {
            f.write_char('{')?;
            write_list(f, args)?;
            f.write_char('}')?;
        }
        Ok(())
    }
}

/// A pattern together with the table it is in, so that it can be printed.
struct Printed<'p, 'a>(&'p Patterns<'a>, PatternId);

/// What is still to be printed.
enum Work {
    Pattern(PatternId),
    Text(&'static str),
}

impl Display for Printed<'_, '_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut pending = vec![Work::Pattern(self.1)];
        while let Some(work) = pending.pop() {
            match work {
                Work::Text(text) => f.write_str(text)?,
                Work::Pattern(id) => write_start(f, self.0.get(id), &mut pending)?,
            }
        }
        Ok(())
    }
}

/// Writes a pattern up to its arguments, and leaves those in `pending`.
fn write_start(f: &mut Formatter, pattern: &Pattern, pending: &mut Vec<Work>) -> fmt::Result {
    match pattern {
        Pattern::Variable { name, sort } => write!(f, "{name}:{sort}"),
        Pattern::String(text) => write_string(f, text),
        Pattern::Application { symbol, sorts, args } => {
            write!(f, "{symbol}{{")?;
            write_list(f, sorts)?;
            pending.push(Work::Text(")"));
            for (index, &arg) in args.iter().enumerate().rev() {
                let before = if index > 0 { ", " } else { "" };
                pending.extend([Work::Pattern(arg), Work::Text(before)]);
            }
            f.write_str("}(")
        }
    }
}

impl Patterns<'_> {
    /// A pattern as KORE text.
    pub fn print(&self, id: PatternId) -> impl Display {
        Printed(self, id)
    }

    fn attributes(&self, f: &mut Formatter, attributes: &[PatternId]) -> fmt::Result {
        f.write_char('[')?;
        write_list(f, attributes.iter().map(|&id| self.print(id)))?;
        f.write_char(']')
    }
}

impl Display for File<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.patterns.attributes(f, &self.attributes)?;
        writeln!(f)?;
        for module in &self.modules {
            writeln!(f)?;
            self.write_module(f, module)?;
        }
        Ok(())
    }
}

impl File<'_> {
    fn write_module(&self, f: &mut Formatter, module: &Module) -> fmt::Result {
        writeln!(f, "module {}", module.name)?;
        for sentence in &module.sentences {
            f.write_str("  ")?;
            self.write_sentence(f, sentence)?;
            writeln!(f)?;
        }
        f.write_str("endmodule ")?;
        self.patterns.attributes(f, &module.attributes)?;
        writeln!(f)
    }

    fn write_sentence(&self, f: &mut Formatter, sentence: &Sentence) -> fmt::Result {
        match &sentence.kind {
            SentenceKind::Import(module) => write!(f, "import {module}")?,
            SentenceKind::Sort { hooked, name, parameters } => {
                write!(f, "{}sort {name}", prefix(*hooked))?;
                write_parameters(f, parameters)?;
            }
            SentenceKind::Symbol { hooked, name, parameters, args, result, alias } => {
                let keyword = if alias.is_some() { "alias" } else { "symbol" };
                write!(f, "{}{keyword} {name}", prefix(*hooked))?;
                write_parameters(f, parameters)?;
                f.write_char('(')?;
                write_list(f, args)?;
                write!(f, ") : {result}")?;
                if let &Some(alias) = alias {
                    self.write_alias(f, alias)?;
                }
            }
            SentenceKind::Axiom { claim, parameters, pattern } => {
                f.write_str(if *claim { "claim" } else { "axiom" })?;
                write_parameters(f, parameters)?;
                write!(f, " {}", self.patterns.print(*pattern))?;
            }
        }
        f.write_char(' ')?;
        self.patterns.attributes(f, &sentence.attributes)
    }

    fn write_alias(&self, f: &mut Formatter, (left, right): (PatternId, PatternId)) -> fmt::Result {
        write!(f, " where {} := {}", self.patterns.print(left), self.patterns.print(right))
    }
}

/// A name with this in front has a meaning that is built in.
fn prefix(hooked: bool) -> &'static str {
    if hooked { "hooked-" } else { "" }
}

fn write_parameters(f: &mut Formatter, parameters: &[&str]) -> fmt::Result {
    f.write_char('{')?;
    write_list(f, parameters)?;
    f.write_char('}')
}
