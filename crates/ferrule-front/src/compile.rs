//! Compiles a definition, one step after the other.

use crate::attributes::Attributes;
use crate::cells::{self, CellId, Cells, Collection, Count, Inside, Written};
use crate::complete::{complete, complete_inside};
use crate::emit::Emitter;
use crate::grammar::{CellShape, Grammar, Slot};
use crate::language::{Kind, Language, Order, ProductionId, Role, SortId, SymbolId};
use crate::macros::Macros;
use crate::modules::Modules;
use crate::outer::{self, Module, Sentence, Text, TextKind};
use crate::program::Compiled;
use crate::rule::{Heating, Rule, RuleKind};
use crate::show::Shapes;
use crate::source::{Place, Problem, Sources, problem};
use crate::streams;
use crate::term::{Side, Term};
use crate::tree::Reader;
use crate::typing::{Typed, Typer};
use ferrule_kore::Error;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::{fs, io};

/// The module for the rules that Ferrule adds.
const ADDED: &str = "FERRULE-ADDED";

/// Compiles the text of a `.k` file. The main module is the one with the name of the file in
/// capitals, unless it is given. The syntax of programs is in the module with `-SYNTAX` behind that
/// name, if there is one.
///
/// # Errors
///
/// If something in the file is wrong or not supported. The error says where.
pub fn compile(file: &str, text: &str, main: Option<&str>) -> Result<Compiled, Error> {
    compile_with(file, text, main, |name| fs::read_to_string(name))
}

/// Like [`compile`], but gets the files that `requires` names from this function.
///
/// # Errors
///
/// The same.
pub fn compile_with(
    file: &str,
    text: &str,
    main: Option<&str>,
    read: impl Fn(&str) -> io::Result<String>,
) -> Result<Compiled, Error> {
    let mut sources = Sources::default();
    let modules = Modules::read(&mut sources, file, text.to_owned(), &read)?;
    // The library comes first, and what Ferrule writes itself is added later.
    let files = sources.files[1..].iter().map(|file| (file.name.clone(), file.text.clone()));
    let files = files.collect();
    match Compiler::new(&mut sources, modules, file, main).and_then(Compiler::run) {
        Ok(compiled) => Ok(Compiled { files, ..compiled }),
        Err((place, message)) => Err(sources.error(place, message)),
    }
}

/// The text of a rule, claim or context.
fn rule_text(sentence: &Sentence) -> Option<&Text> {
    match sentence {
        Sentence::Text(text) if text.kind != TextKind::Configuration => Some(text),
        _ => None,
    }
}

/// Every variable has to get its value on the left side. A claim can say that there is a value.
fn check_variables(typed: &Typed, is_claim: bool) -> Result<(), String> {
    let [left, right] = [Side::Left, Side::Right].map(|side| typed.body.clone().side(side));
    let known = left.names();
    let any = |term: &Term| term.names().into_iter().find(|name| name.starts_with('?'));
    if let Some(name) = typed.requires.as_ref().and_then(any).filter(|_| is_claim) {
        return Err(format!("'{name}' is only for what comes after '=>'"));
    }
    let conditions = typed.requires.iter().chain(&typed.ensures);
    let mut used = [&right].into_iter().chain(conditions).flat_map(Term::names);
    let is_known = |name: &str| {
        known.iter().any(|own| **own == *name) || name.starts_with(if is_claim { '?' } else { '!' })
    };
    match used.find(|name| !is_known(name)).as_deref() {
        None => Ok(()),
        Some(name) if name.starts_with('?') => {
            Err(format!("'{name}', which stands for any value, isn't supported here"))
        }
        // The tree gives each `_` a number.
        Some(name) if name.starts_with('_') && name[1..].parse::<usize>().is_ok() => {
            Err("the right side has a '_' that nothing gives a value".to_owned())
        }
        Some(name) => Err(format!("the variable '{name}' isn't on the left side")),
    }
}

/// Some attributes only have a meaning on a simplification rule, and others have none there.
fn check_simplification(typed: &Typed, attributes: &Attributes) -> Result<(), Problem> {
    let Some(place) = attributes.place("simplification") else {
        let wrong =
            ["concrete", "symbolic", "trusted"].into_iter().find(|name| attributes.has(name));
        return match wrong {
            Some(name) => {
                let place = attributes.place(name).unwrap_or_default();
                problem(place, format!("'{name}' is only for a simplification rule"))
            }
            None => Ok(()),
        };
    };
    if let Some(name) =
        ["priority", "owise", "anywhere"].into_iter().find(|name| attributes.has(name))
    {
        let place = attributes.place(name).unwrap_or_default();
        return problem(place, format!("a simplification rule can't have '{name}'"));
    }
    if typed.ensures.is_some() {
        return problem(place, "'ensures' isn't supported on a simplification rule");
    }
    if attributes.text("simplification").is_some_and(|text| !text.is_empty()) {
        attributes.number("simplification")?;
    }
    let known = typed.body.clone().side(Side::Left).names();
    for kind in ["concrete", "symbolic"] {
        let unknown = attributes.names(kind).find(|&name| !known.iter().any(|own| **own == *name));
        if let Some(name) = unknown {
            let place = attributes.place(kind).unwrap_or_default();
            return problem(place, format!("the variable '{name}' isn't on the left side"));
        }
    }
    Ok(())
}

struct Compiler<'s> {
    sources: &'s mut Sources,
    modules: Modules,
    main: usize,
    syntax: usize,
    language: Language,
    cells: Cells,
}

/// A sentence that was read with the grammar of its module.
struct Parsed {
    kind: TextKind,
    place: Place,
    label: Option<String>,
    attributes: Attributes,
    typed: Typed,
}

impl<'s> Compiler<'s> {
    fn new(
        sources: &'s mut Sources,
        mut modules: Modules,
        file: &str,
        main: Option<&str>,
    ) -> Result<Compiler<'s>, Problem> {
        let stem = Path::new(file).file_stem().unwrap_or_default().to_string_lossy().to_uppercase();
        let main = main.unwrap_or(&stem).to_owned();
        // The library is file 0, and this is the next one.
        let start = Place { file: 1, at: 0 };
        let Some(index) = modules.find(&main) else {
            return problem(
                start,
                format!("there is no module '{main}': say which is the main one"),
            );
        };
        let syntax = modules.find(&format!("{main}-SYNTAX")).unwrap_or(index);
        let names = [index, syntax].map(|index| modules.list[index].name.clone());
        // Every configuration needs these, whether or not the definition imports them.
        let library = ["MAP", "INT", "BOOL", "K-IO"].map(|name| modules.find(name));
        modules.keep(&[&[index, syntax][..], &library.map(Option::unwrap)].concat())?;
        let [main, syntax] = names.map(|name| modules.find(&name).expect("it was kept"));
        let language = Language::new(&modules)?;
        let cells = Cells { list: Vec::new() };
        Ok(Compiler { sources, modules, main, syntax, language, cells })
    }

    fn run(mut self) -> Result<Compiled, Problem> {
        self.add_configuration()?;
        if let Some(found) = self.language.undeclared() {
            return Err(found);
        }
        let order = self.whole_order();
        let parsed = self.read_sentences()?;
        let (macros, rules) = self.all_rules(parsed, &order)?;
        let emitter = Emitter { language: &self.language, order: &order };
        let kore = emitter.definition(&self.cells, &rules, self.sources)?;
        let mut compiled = Compiled {
            kore,
            grammar: self.program_grammar()?,
            start: self.start_sort(),
            language: self.language,
            order,
            macros,
            cells: self.cells,
            shapes: Shapes::default(),
            files: Vec::new(),
        };
        compiled.shapes = Shapes::new(&compiled);
        Ok(compiled)
    }

    fn program_grammar(&self) -> Result<Grammar, Problem> {
        let visible = self.modules.visible(self.syntax, true);
        Grammar::for_programs(&self.language, &self.sentences(&visible), &visible)
    }

    /// The macros, and every rule with the whole configuration in it.
    fn all_rules(
        &mut self,
        parsed: Vec<Parsed>,
        order: &Order,
    ) -> Result<(Macros, Vec<Rule>), Problem> {
        let mut rules = self.rules(parsed)?;
        rules.extend(self.requests(&rules));
        let (macros, rules): (Vec<Rule>, Vec<Rule>) =
            rules.into_iter().partition(|rule| rule.kind == RuleKind::Macro);
        let macros = Macros::new(macros)?;
        let rules = rules.into_iter().chain(self.initializers());
        let rules = rules.map(|rule| self.finish(&macros, order, rule));
        let mut rules: Vec<Rule> = rules.collect::<Result<_, _>>()?;
        self.add_sort_rules(&mut rules);
        Ok((macros, rules))
    }

    fn sentences(&self, visible: &BTreeSet<usize>) -> Vec<&Sentence> {
        visible.iter().flat_map(|&module| &self.modules.list[module].sentences).collect()
    }

    /// Which sorts belong to which, with every module taken together.
    fn whole_order(&self) -> Order {
        let subsorts = self.language.productions.iter().filter_map(|production| {
            let Kind::Subsort(small) = production.kind else { return None };
            Some((small, production.sort))
        });
        Order::new(self.language.sorts.len(), subsorts)
    }

    /// Reads one text with the grammar of a module.
    fn read(
        &self,
        grammar: &Grammar,
        place: Place,
        text: &str,
        slot: Slot,
        expected: Option<SortId>,
    ) -> Result<Typed, Problem> {
        let overloads: HashSet<(ProductionId, ProductionId)> =
            self.language.overloads(&grammar.order).into_iter().collect();
        let cells = &self.cells;
        let language = &self.language;
        let reader = Reader { language, grammar, overloads: &overloads };
        let ways = reader.read(place, text, slot, false)?;
        Typer { language, grammar, cells, overloads: &overloads }.choose(&ways, expected)
    }

    // The configuration.

    fn add_configuration(&mut self) -> Result<(), Problem> {
        let (module, place, text) = self.written_configuration()?;
        let mut written = cells::read(place, &text)?;
        let more = |name: &str, inside| Written {
            place,
            name: name.to_owned(),
            attributes: Attributes::default(),
            inside,
        };
        written.push(more("generatedCounter", Inside::Text(place, "0".to_owned())));
        let top = more("generatedTop", Inside::Cells(written));
        let visible = self.modules.visible(module, false);
        let grammar = Grammar::for_rules(&self.language, &self.sentences(&visible), &visible, &[])?;
        let mut rules = String::new();
        self.add_cell(&grammar, &top, &mut rules)?;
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
        let parsed = outer::parse(file, self.sources.text(file))?;
        let sentences = parsed.modules.into_iter().flat_map(|module| module.sentences);
        let imports = Vec::new();
        let place = Place { file, at: 0 };
        self.modules.list.push(Module {
            name: ADDED.to_owned(),
            place,
            imports,
            sentences: sentences.collect(),
        });
        Ok(())
    }

    // Rules and contexts.

    fn read_sentences(&self) -> Result<Vec<Parsed>, Problem> {
        let shape = |id| {
            let cell = self.cells.cell(id);
            CellShape { id, name: cell.name.clone(), sort: cell.sort, content: cell.content }
        };
        let shapes: Vec<CellShape> = self.cells.ids().map(shape).collect();
        let mut parsed = Vec::new();
        for (index, module) in self.modules.list.iter().enumerate() {
            let texts = module.sentences.iter().filter_map(rule_text).collect::<Vec<&Text>>();
            if texts.is_empty() {
                continue; // Making a grammar takes a while.
            }
            let grammar = self.rule_grammar(index, &shapes)?;
            for text in texts {
                parsed.push(self.read_sentence(&grammar, text)?);
            }
        }
        Ok(parsed)
    }

    fn rule_grammar(&self, module: usize, shapes: &[CellShape]) -> Result<Grammar, Problem> {
        // The rules that Ferrule adds need the library, and nothing of the definition.
        let is_added = self.modules.list[module].name == ADDED;
        let library = self.modules.find("K-IO").filter(|_| is_added);
        let visible = self.modules.visible(library.unwrap_or(module), false);
        Grammar::for_rules(&self.language, &self.sentences(&visible), &visible, shapes)
    }

    fn read_sentence(&self, grammar: &Grammar, text: &Text) -> Result<Parsed, Problem> {
        // A rule with `anywhere` can't put anything there that doesn't belong to the same sort.
        let expected = (!text.attributes.has("anywhere")).then_some(SortId::K);
        let typed = self.read(grammar, text.place, &text.text, Slot::Rule, expected)?;
        Ok(Parsed {
            kind: text.kind,
            place: text.place,
            label: text.label.clone().or(text.attributes.text("label").map(str::to_owned)),
            attributes: text.attributes.clone(),
            typed,
        })
    }

    fn rules(&mut self, parsed: Vec<Parsed>) -> Result<Vec<Rule>, Problem> {
        let mut rules = Vec::new();
        let mut contexts = Vec::new();
        for sentence in parsed {
            if sentence.kind == TextKind::Context {
                contexts.push(sentence);
            } else {
                rules.push(self.rule(sentence)?);
            }
        }
        let mut heating = Heating::new(&mut self.language);
        heating.strict()?;
        for Parsed { place, attributes, typed, .. } in contexts {
            heating.context(place, typed.body, typed.requires, attributes.text("result"))?;
        }
        rules.append(&mut heating.rules);
        Ok(rules)
    }

    fn rule(&self, sentence: Parsed) -> Result<Rule, Problem> {
        let Parsed { place, label, attributes, typed, kind } = sentence;
        if !typed.body.has_rewrite() {
            return problem(place, "a rule needs '=>'");
        }
        let is_claim = kind == TextKind::Claim;
        check_variables(&typed, is_claim).map_err(|message| (place, message))?;
        if !is_claim {
            check_simplification(&typed, &attributes)?;
        }
        let kind = match typed.body.clone().side(Side::Left) {
            _ if attributes.has("macro") => RuleKind::Macro,
            _ if attributes.has("anywhere") => RuleKind::Equation,
            Term::Apply(symbol, _, _) => match self.language.symbol(symbol).role {
                Role::Function | Role::Total if attributes.has("simplification") => {
                    RuleKind::Simplification
                }
                Role::Macro => RuleKind::Macro,
                Role::Function | Role::Total => RuleKind::Equation,
                Role::Constructor => RuleKind::Step,
            },
            _ => RuleKind::Step,
        };
        if let Some(place) = attributes.place("simplification")
            && kind != RuleKind::Simplification
        {
            return problem(place, "a simplification rule is about a call of a function");
        }
        let kind = match kind {
            RuleKind::Step if is_claim => RuleKind::Claim,
            _ if is_claim => return problem(place, "a claim about a function isn't supported"),
            kind => kind,
        };
        Ok(Rule {
            place,
            kind,
            body: typed.body,
            requires: typed.requires,
            ensures: typed.ensures,
            priority: attributes.number("priority")?,
            owise: attributes.has("owise"),
            label,
            attributes,
        })
    }

    /// The rules that ask for input where a rule of the definition reads it.
    fn requests(&self, rules: &[Rule]) -> Vec<Rule> {
        let find = |name: &str| self.language.find_symbol(name);
        let Some(buffer) = find("#istream(_)_K-IO_Stream_Int") else { return Vec::new() };
        let is_stdin = |id: &CellId| {
            let initial = self.cells.cell(*id).initial.as_ref();
            let reads =
                |term: &Term| matches!(term, Term::Apply(symbol, _, _) if *symbol == buffer);
            initial.is_some_and(|initial| initial.any(&reads))
        };
        let Some(stdin) = self.cells.ids().find(is_stdin) else { return Vec::new() };
        let steps = rules.iter().filter(|rule| rule.kind == RuleKind::Step);
        steps.filter_map(|rule| streams::request(&self.language, stdin, rule)).collect()
    }

    /// Applies the macros in a rule, and gives it the whole configuration.
    fn finish(&self, macros: &Macros, order: &Order, rule: Rule) -> Result<Rule, Problem> {
        let language = &self.language;
        let expand = |term| macros.expand(language, order, term);
        let complete = |term| match rule.kind {
            RuleKind::Step | RuleKind::Claim => complete(language, &self.cells, term),
            _ => complete_inside(language, &self.cells, term),
        };
        let body = complete(expand(rule.body)).map_err(|message| (rule.place, message))?;
        let requires = rule.requires.map(expand);
        let ensures = rule.ensures.map(expand);
        Ok(Rule { body, requires, ensures, ..rule })
    }

    /// For each cell, the function that builds it as it is at the start.
    fn initializers(&self) -> Vec<Rule> {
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

    /// The rules of the functions `isExp` and `project:Exp`, for the sorts that use them.
    fn add_sort_rules(&self, rules: &mut Vec<Rule>) {
        let used = Emitter::used(rules);
        let boolean = |text: &str| Term::Token(SortId::BOOL, text.to_owned());
        for symbol in used {
            let name = &self.language.symbol(symbol).name;
            let apply =
                |sort| Term::Apply(symbol, SortId::K, vec![Term::Variable("X".into(), sort)]);
            let add = |left, right| Rule::new(Place::default(), RuleKind::Equation, left, right);
            let [project, is] = ["project:", "is"].map(|start| {
                name.strip_prefix(start).and_then(|name| self.language.find_sort(name))
            });
            if let Some(sort) = project {
                rules.push(add(apply(sort), Term::Variable("X".into(), sort)));
            } else if let Some(sort) = is.filter(|_| self.is_sort_test(symbol)) {
                rules.push(add(apply(sort), boolean("true")));
                rules.push(Rule { owise: true, ..add(apply(SortId::K), boolean("false")) });
            }
        }
    }

    fn is_sort_test(&self, symbol: SymbolId) -> bool {
        let symbol = self.language.symbol(symbol);
        symbol.result == SortId::BOOL && symbol.args == [SortId::K]
    }

    /// The sort of programs, which the configuration says with `$PGM:Pgm`.
    fn start_sort(&self) -> SortId {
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
