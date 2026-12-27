//! Rules, and the ones that `strict` and contexts stand for.

use crate::attributes::Attributes;
use crate::language::{Kind, Language, Production, Role, SortId, Symbol, SymbolId, sorts_in};
use crate::source::{Place, Problem, problem};
use crate::term::{Side, Term};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RuleKind {
    /// It rewrites the configuration.
    Step,
    /// It says what a function gives, or replaces a constructor wherever it stands.
    Equation,
    /// It is applied before anything runs.
    Macro,
    /// It is only used with unknown values.
    Simplification,
    /// It isn't used for running, but has to be proved.
    Claim,
}

#[derive(Clone, Debug)]
pub(crate) struct Rule {
    pub(crate) place: Place,
    pub(crate) kind: RuleKind,
    pub(crate) body: Term,
    pub(crate) requires: Option<Term>,
    pub(crate) ensures: Option<Term>,
    pub(crate) priority: Option<i32>,
    pub(crate) owise: bool,
    pub(crate) label: Option<String>,
    /// As they were written.
    pub(crate) attributes: Attributes,
}

impl Rule {
    pub(crate) fn new(place: Place, kind: RuleKind, left: Term, right: Term) -> Rule {
        Rule {
            place,
            kind,
            body: Term::Rewrite(Box::new(left), Box::new(right)),
            requires: None,
            ensures: None,
            priority: None,
            owise: false,
            label: None,
            attributes: Attributes::default(),
        }
    }
}

/// The variable for the part that is worked out first.
const HOLE: &str = "HOLE";

/// Makes the rules that take a part out of a term to work it out, and put its result back.
pub(crate) struct Heating<'h> {
    pub(crate) language: &'h mut Language,
    pub(crate) rules: Vec<Rule>,
    /// How many contexts have asked for each name of a freezer.
    names: HashMap<String, usize>,
}

/// One part of a term that is worked out by itself.
struct Heated {
    place: Place,
    /// The term, with the variable `HOLE` in it.
    whole: Term,
    /// What is worked out, which is `HOLE` or something around it.
    part: Term,
    requires: Option<Term>,
    /// The function that says whether something is a result.
    result: SymbolId,
}

impl Heating<'_> {
    pub(crate) fn new(language: &mut Language) -> Heating<'_> {
        Heating { language, rules: Vec::new(), names: HashMap::new() }
    }

    /// The rules for every production with `strict` or `seqstrict`.
    pub(crate) fn strict(&mut self) -> Result<(), Problem> {
        for production in self.language.productions.clone() {
            let Kind::Symbol(symbol) = production.kind else { continue };
            for name in ["strict", "seqstrict"] {
                let Some(positions) = positions(&production, name)? else { continue };
                self.strict_production(&production, symbol, name, &positions)?;
            }
        }
        Ok(())
    }

    fn strict_production(
        &mut self,
        production: &Production,
        symbol: SymbolId,
        name: &str,
        positions: &[usize],
    ) -> Result<(), Problem> {
        let place = production.place;
        let result = production.attributes.text("result").unwrap_or("KResult");
        let result = self.is_result(place, result)?;
        let sorts = sorts_in(&production.parts);
        for (count, &position) in positions.iter().enumerate() {
            let earlier = if name == "seqstrict" { &positions[..count] } else { &[] };
            self.strict_in(place, symbol, &sorts, position, result, earlier)?;
        }
        if production.attributes.has("hybrid") {
            self.hybrid(place, symbol, &sorts, positions, result);
        }
        Ok(())
    }

    fn is_result(&self, place: Place, sort: &str) -> Result<SymbolId, Problem> {
        match self.language.find_symbol(&format!("is{sort}")) {
            Some(symbol) => Ok(symbol),
            None => problem(place, format!("unknown sort '{sort}'")),
        }
    }

    fn strict_in(
        &mut self,
        place: Place,
        symbol: SymbolId,
        sorts: &[SortId],
        position: usize,
        result: SymbolId,
        earlier: &[usize],
    ) -> Result<(), Problem> {
        let variable = |index: usize| {
            let sort = sorts[index];
            match index == position {
                // Only one computation at a time can be worked out.
                true if sort == SortId::K => Term::Variable(HOLE.into(), SortId::ITEM),
                true => Term::Variable(HOLE.into(), sort),
                false => Term::Variable(format!("K{index}").into(), sort),
            }
        };
        let args: Vec<Term> = (0..sorts.len()).map(variable).collect();
        let is_done = |&index: &usize| Term::Apply(result, SortId::K, vec![args[index].clone()]);
        let requires = earlier.iter().map(is_done).reduce(|a, b| self.both(a, b));
        let part = args[position].clone();
        let whole = Term::Apply(symbol, SortId::K, args.clone());
        self.add(Heated { place, whole, part, requires, result })
    }

    /// A term that is a result as soon as its parts are.
    fn hybrid(
        &mut self,
        place: Place,
        symbol: SymbolId,
        sorts: &[SortId],
        positions: &[usize],
        result: SymbolId,
    ) {
        let variable =
            |(index, sort): (usize, &SortId)| Term::Variable(format!("K{index}").into(), *sort);
        let args: Vec<Term> = sorts.iter().enumerate().map(variable).collect();
        let is_result = |term: Term| Term::Apply(result, SortId::K, vec![term]);
        let conditions = positions.iter().map(|&index| is_result(args[index].clone()));
        let requires = conditions.reduce(|a, b| self.both(a, b));
        let left = is_result(Term::Apply(symbol, SortId::K, args.clone()));
        let right = Term::Token(SortId::BOOL, "true".to_owned());
        let rule = Rule::new(place, RuleKind::Equation, left, right);
        self.rules.push(Rule { requires, ..rule });
    }

    /// The rules for a `context` sentence.
    pub(crate) fn context(
        &mut self,
        place: Place,
        body: Term,
        requires: Option<Term>,
        result: Option<&str>,
    ) -> Result<(), Problem> {
        let whole = body.clone().side(Side::Left);
        let mut holes = 0;
        whole.visit(&mut |term| holes += usize::from(is_hole(term)));
        if holes != 1 {
            return problem(place, "a context needs the variable HOLE exactly once");
        }
        let mut part = None;
        body.visit(&mut |term| match term {
            Term::Rewrite(left, right) if is_hole(left) => part = Some((**right).clone()),
            Term::Variable(..) if is_hole(term) => {
                part.get_or_insert_with(|| term.clone());
            }
            _ => {}
        });
        let is_inner = |term: &Term| matches!(term, Term::Rewrite(left, _) if !is_hole(left));
        if body.any(&is_inner) {
            return problem(place, "in a context, only HOLE can be rewritten");
        }
        let result = self.is_result(place, result.unwrap_or("KResult"))?;
        let part = part.expect("the variable was counted");
        self.add(Heated { place, whole, part, requires, result })
    }

    fn both(&self, a: Term, b: Term) -> Term {
        let and = self.language.find_symbol("_andBool_").expect("the library is always there");
        Term::Apply(and, SortId::K, vec![a, b])
    }

    fn add(&mut self, heated: Heated) -> Result<(), Problem> {
        let Term::Apply(top, _, _) = heated.whole else {
            return problem(heated.place, "this can't be the start of a computation");
        };
        let (hole, frozen) = self.freeze(heated.place, top, &heated.whole)?;
        let taken_out = Term::Sequence(vec![heated.part, frozen]);
        let is_done = Term::Apply(heated.result, SortId::K, vec![hole]);
        let not = self.language.find_symbol("notBool_").expect("the library is always there");
        let mut heat = Term::Apply(not, SortId::K, vec![is_done.clone()]);
        if let Some(requires) = heated.requires {
            heat = self.both(requires, heat);
        }
        self.step(heated.place, &heated.whole, &taken_out, heat);
        self.step(heated.place, &taken_out, &heated.whole, is_done);
        Ok(())
    }

    fn step(&mut self, place: Place, left: &Term, right: &Term, requires: Term) {
        let rule = Rule::new(place, RuleKind::Step, left.clone(), right.clone());
        self.rules.push(Rule { requires: Some(requires), ..rule });
    }

    /// The variable `HOLE`, and a term that keeps the other variables until its result is there.
    fn freeze(
        &mut self,
        place: Place,
        top: SymbolId,
        whole: &Term,
    ) -> Result<(Term, Term), Problem> {
        let mut variables: Vec<Term> = Vec::new();
        whole.visit(&mut |term| {
            if matches!(term, Term::Variable(..)) && !variables.contains(term) {
                variables.push(term.clone());
            }
        });
        let at = variables.iter().position(is_hole).expect("it is in there");
        let hole = variables.remove(at);
        let mut name = format!("#freezer{}{at}_", self.language.symbol(top).name);
        let uses = self.names.entry(name.clone()).or_default();
        *uses += 1;
        if *uses > 1 {
            name = format!("{name}{uses}");
        }
        let freezer = Symbol {
            name,
            args: vec![SortId::K; variables.len()],
            result: SortId::ITEM,
            role: Role::Constructor,
            hook: None,
            widths: None,
        };
        let freezer = self.language.add_symbol(freezer).map_err(|message| (place, message))?;
        Ok((hole, Term::Apply(freezer, SortId::K, variables)))
    }
}

fn is_hole(term: &Term) -> bool {
    matches!(term, Term::Variable(name, _) if **name == *HOLE)
}

/// Which arguments `strict(1, 3)` names, counted from 0. Without a list, it is all of them.
fn positions(production: &Production, name: &str) -> Result<Option<Vec<usize>>, Problem> {
    let Some(text) = production.attributes.text(name) else { return Ok(None) };
    let count = sorts_in(&production.parts).len();
    if text.is_empty() {
        return Ok(Some((0..count).collect()));
    }
    let numbers = production.attributes.names(name).map(|text| {
        let number = text.parse().ok().filter(|number| (1..=count).contains(number));
        number.map(|number| number - 1)
    });
    match numbers.collect::<Option<Vec<usize>>>() {
        Some(numbers) => Ok(Some(numbers)),
        None => {
            let place = production.attributes.place(name).unwrap_or(production.place);
            problem(place, format!("'{name}' needs the numbers of arguments, from 1 to {count}"))
        }
    }
}
