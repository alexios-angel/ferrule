//! Asks about code in the tree of one language.

use ferrule_check::{Did, Facts, Match, Pair, Program, Rule, Verdict, check_rule, equivalent};
use ferrule_engine::{Interrupted, Limits};
use ferrule_language::{Language, Target};
use ferrule_symbolic::{GaveUp, Options};
use ferrule_term::{Store, TermId};
use std::time::Duration;

pub struct Tree(Language);

/// An answer with its input as text, which is easier to look at.
pub type Answer = Result<Option<Seen>, GaveUp>;

#[derive(Debug)]
#[allow(dead_code, reason = "not every test looks at everything")]
pub struct Seen {
    pub input: String,
    pub what: String,
    pub did: [String; 2],
    pub at: [Option<i64>; 2],
    pub case: String,
}

impl Tree {
    pub fn load(language: &str) -> Tree {
        let target = Target { language: Some(language), ..Target::default() };
        Tree(Language::builtin("tree", &target).unwrap_or_else(|error| panic!("{error}")))
    }

    fn program(&self, text: &str) -> Program<'_> {
        let engine = &self.0.engine;
        let mut store = engine.definition().new_store();
        let term = self.0.parse(&mut store, "text", text, None);
        Program { engine, store, term: term.unwrap_or_else(|error| panic!("{error}\n{text}")) }
    }

    /// Whether the second program means the same as the first one.
    #[allow(dead_code, reason = "some tests only look at rules")]
    pub fn compare(
        &self,
        original: &str,
        proposed: &str,
        facts: Facts,
        loops: &[[i64; 2]],
    ) -> Answer {
        self.compare_until([original, proposed], facts, loops, &mut || false)
    }

    /// The same, but somebody may want to stop.
    #[allow(dead_code, reason = "some tests only look at rules")]
    pub fn compare_until(
        &self,
        [original, proposed]: [&str; 2],
        facts: Facts,
        loops: &[[i64; 2]],
        interrupted: Interrupted,
    ) -> Answer {
        let mut pair = Pair::new(self.program(original), self.program(proposed), options());
        pair.facts = facts;
        let hint = |&places| Match { places, variables: Ok(vec![]) };
        pair.matching = loops.iter().map(hint).collect();
        let answer = equivalent(&mut pair, interrupted)?;
        Ok(self.seen(answer, [&pair.original.store, &pair.proposed.store], None))
    }

    #[allow(dead_code, reason = "some tests only look at programs")]
    pub fn rule(&self, before: &str, after: &str, requires: &str) -> Answer {
        let engine = &self.0.engine;
        let mut store = engine.definition().new_store();
        let term = self.0.rule(&mut store, [before, after, requires]).unwrap();
        let mut rule = Rule::new(engine, store, term, options());
        let answer = check_rule(&mut rule, &mut || false)?;
        Ok(self.seen(answer, [&rule.store; 2], rule.types.zip(rule.values)))
    }

    fn seen(
        &self,
        answer: Verdict,
        stores: [&Store; 2],
        case: Option<(TermId, TermId)>,
    ) -> Option<Seen> {
        let Verdict::Different(found) = answer else { return None };
        let did = [0, 1].map(|number: usize| {
            let Did { words, term } = &found.did[number];
            let term = term.map(|term| self.0.show(stores[number], term));
            [words.clone(), term.unwrap_or_default()].join(" ")
        });
        let case = case.map(|(types, values)| {
            [types, values].map(|map| self.0.show(stores[0], map)).join(" with ")
        });
        Some(Seen {
            input: self.0.show(stores[0], found.input),
            what: found.what.to_string(),
            did,
            at: found.at,
            case: case.unwrap_or_default(),
        })
    }
}

fn options() -> Options {
    let limits = Limits { time: Duration::from_secs(60), ..Limits::default() };
    Options { limits, ..Options::default() }
}
