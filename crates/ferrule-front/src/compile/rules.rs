//! Reads the rules, claims and contexts, and brings them into the form that KORE wants.

use super::{ADDED, Compiler};
use crate::attributes::Attributes;
use crate::complete::{complete, complete_inside};
use crate::emit::Emitter;
use crate::grammar::{CellShape, Grammar, Slot};
use crate::language::{Order, Role, SortId, SymbolId};
use crate::macros::Macros;
use crate::outer::{Sentence, Text, TextKind};
use crate::rule::{Heating, Rule, RuleKind};
use crate::source::{Place, Problem, problem};
use crate::streams;
use crate::term::{CellId, Side, Term};
use crate::typing::Typed;

/// A sentence that was read with the grammar of its module.
struct Parsed {
    kind: TextKind,
    place: Place,
    label: Option<String>,
    attributes: Attributes,
    typed: Typed,
}

impl Compiler<'_> {
    /// The macros, and every rule with the whole configuration in it.
    pub(super) fn all_rules(&mut self, order: &Order) -> Result<(Macros, Vec<Rule>), Problem> {
        let parsed = self.read_sentences()?;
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

    /// The rules in the order of the file. If several with the same priority fit, the first one is
    /// taken.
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
