//! Reads the configuration, and makes the rules that build it when a program starts.

use super::{ADDED, Compiler};
use crate::attributes::Attributes;
use crate::cells::{self, Collection, Count, Inside, Written};
use crate::grammar::{Grammar, Slot};
use crate::language::SortId;
use crate::outer::{Sentence, TextKind};
use crate::parser::parse;
use crate::rule::{Rule, RuleKind};
use crate::source::{Place, Problem, problem};
use crate::streams;
use crate::term::{CellId, Term};

impl Compiler<'_> {
    pub(super) fn add_configuration(&mut self) -> Result<(), Problem> {
        let (module, place, text) = self.written_configuration()?;
        let mut rules = String::new();
        let mut cells = self.add_cells(module, place, &text, &mut rules)?;
        // That module may not know what a number is, or have its own.
        let integers = self.modules.find("INT-SYNTAX").expect("the library is always there");
        let counter = "<generatedCounter> 0 </generatedCounter>";
        cells.extend(self.add_cells(integers, place, counter, &mut rules)?);
        let top = Written {
            place,
            name: "generatedTop".to_owned(),
            attributes: Attributes::default(),
            inside: Inside::Cells(Vec::new()),
        };
        self.cells.add(&mut self.language, &top, cells, None)?;
        self.cells.finish();
        self.add_stream_rules(&rules)
    }

    /// The text of the configuration, and the module that it is in.
    fn written_configuration(&self) -> Result<(usize, Place, String), Problem> {
        let visible = self.modules.visible(self.main, false);
        let sentences = visible.iter().flat_map(|&module| {
            self.modules.list[module].sentences.iter().map(move |sentence| (module, sentence))
        });
        let mut found = sentences.filter_map(|(module, sentence)| match sentence {
            Sentence::Text(text) if text.kind == TextKind::Configuration => Some((module, text)),
            _ => None,
        });
        let first = found.next();
        if let Some((_, second)) = found.next() {
            return problem(second.place, "this is the second configuration");
        }
        Ok(match first {
            Some((module, text)) => (module, text.place, text.text.clone()),
            None => (self.main, Place::default(), "<k> $PGM:K </k>".to_owned()),
        })
    }

    /// Adds the cells in a text, which is read with what a module knows.
    fn add_cells(
        &mut self,
        module: usize,
        place: Place,
        text: &str,
        rules: &mut String,
    ) -> Result<Vec<CellId>, Problem> {
        let visible = self.modules.visible(module, false);
        let grammar = Grammar::for_rules(&self.language, &self.sentences(&visible), &visible, &[])?;
        cells::read(place, text)?.iter().map(|cell| self.add_cell(&grammar, cell, rules)).collect()
    }

    fn add_cell(
        &mut self,
        grammar: &Grammar,
        written: &Written,
        rules: &mut String,
    ) -> Result<CellId, Problem> {
        if self.cells.find(&written.name).is_some() {
            return problem(written.place, format!("a second cell <{}>", written.name));
        }
        let (place, text) = match &written.inside {
            Inside::Cells(cells) => {
                let children = cells.iter().map(|cell| self.add_cell(grammar, cell, rules));
                let children = children.collect::<Result<Vec<_>, _>>()?;
                return self.cells.add(&mut self.language, written, children, None);
            }
            Inside::Text(place, text) => (*place, &text[..]),
        };
        let text = match written.attributes.text("stream") {
            None => text,
            Some(kind) => {
                let Some((initial, more)) = streams::stream(kind, &written.name) else {
                    return problem(written.place, format!("unknown stream '{kind}'"));
                };
                rules.push_str(&more);
                initial
            }
        };
        let initial = self.initial(grammar, place, text, written.name == "k")?;
        self.cells.add(&mut self.language, written, Vec::new(), Some(initial))
    }

    /// What is in a cell at the start, and its sort. The cell `<k>` always holds a sequence,
    /// whatever stands in it at first.
    fn initial(
        &self,
        grammar: &Grammar,
        place: Place,
        text: &str,
        is_k: bool,
    ) -> Result<(SortId, Term), Problem> {
        let expected = is_k.then_some(SortId::K);
        let body = self.read(grammar, place, text, Slot::Any, expected)?.body;
        Ok((expected.unwrap_or_else(|| body.sort(&self.language)), body))
    }

    /// Puts the rules for input and output into a module of their own.
    fn add_stream_rules(&mut self, rules: &str) -> Result<(), Problem> {
        if rules.is_empty() {
            return Ok(());
        }
        let text = format!("module {ADDED}\n{rules}\nendmodule\n");
        let file = self.sources.add("streams.k", text);
        let parsed = parse(file, self.sources.text(file))?;
        self.modules.list.extend(parsed.modules);
        Ok(())
    }

    /// For each cell, the function that builds it as it is at the start.
    pub(super) fn initializers(&self) -> Vec<Rule> {
        let rule = |id| {
            let start = self.first_content(id);
            Rule::new(self.cells.cell(id).place, RuleKind::Equation, self.initializer(id), start)
        };
        self.cells.ids().map(rule).collect()
    }

    fn initializer(&self, id: CellId) -> Term {
        let cell = self.cells.cell(id);
        let map = self.language.find_sort("Map").expect("the library is always there");
        let input = cell.needs_input.then(|| Term::Variable("Init".into(), map));
        Term::Apply(cell.init, SortId::K, input.into_iter().collect())
    }

    /// A cell as it is at the start. One that can be missing is missing, unless the program goes
    /// into it.
    fn first_content(&self, id: CellId) -> Term {
        let cell = self.cells.cell(id);
        let args = match &cell.initial {
            Some(term) => vec![term.clone()],
            None => cell.children.iter().map(|&child| self.initializer(child)).collect(),
        };
        let key = args.first().cloned();
        let whole = Term::Apply(cell.symbol, SortId::K, args);
        match cell.count {
            Count::Optional(symbol) | Count::Many(Collection { unit: symbol, .. })
                if !cell.needs_input =>
            {
                Term::Apply(symbol, SortId::K, Vec::new())
            }
            Count::One | Count::Optional(_) => whole,
            Count::Many(collection) => {
                let key = key.filter(|_| collection.has_keys);
                Term::Apply(collection.item, SortId::K, key.into_iter().chain([whole]).collect())
            }
        }
    }

    /// The sort of programs, which the configuration says with `$PGM:Pgm`.
    pub(super) fn start_sort(&self) -> SortId {
        let is_program = |term: &Term| matches!(term, Term::Token(SortId::CONFIG_VARIABLE, name) if name == "$PGM");
        // It is `project:Pgm(Map:lookup(Init, "$PGM"))` by now.
        let looks_up = |term: &Term| match term {
            Term::Apply(_, _, args) => args.last().is_some_and(is_program),
            _ => false,
        };
        let mut start = SortId::K;
        let initial = self.cells.ids().filter_map(|cell| self.cells.cell(cell).initial.as_ref());
        for term in initial {
            term.visit(&mut |term| match term {
                Term::Apply(symbol, _, args) if args.first().is_some_and(looks_up) => {
                    start = self.language.symbol(*symbol).result;
                }
                _ => {}
            });
        }
        start
    }
}
