//! Loads the definitions that come with Ferrule, and asks about programs in them.

use ferrule_check::{Did, Facts, Match, Pair, Program, Rule, Verdict, check_rule, equivalent};
use ferrule_engine::{Engine, Limits};
use ferrule_front::Compiled;
use ferrule_kore::Definition;
use ferrule_symbolic::{GaveUp, Options};
use ferrule_term::{Store, SymbolId, TermId};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct Language {
    syntax: Mutex<Compiled>,
    pub engine: Engine,
}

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

impl Language {
    pub fn load(name: &str, language: &str) -> Language {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../definitions");
        let file = folder.join(name);
        let text = std::fs::read_to_string(&file).unwrap();
        let read = |name: &str| {
            let text = std::fs::read_to_string(name)?;
            Ok(text.replace("rule language => \"c\"", &format!("rule language => \"{language}\"")))
        };
        let syntax = ferrule_front::compile_with(&file.to_string_lossy(), &text, None, read);
        let syntax = syntax.unwrap_or_else(|error| panic!("{error}"));
        let definition = Definition::from_kore("compiled.kore", syntax.kore()).unwrap();
        let engine = Engine::new(definition).unwrap_or_else(|refusal| panic!("{refusal}"));
        Language { syntax: Mutex::new(syntax), engine }
    }

    fn store(&self) -> Store {
        Store::above(Arc::clone(&self.engine.definition().store))
    }

    fn parse(&self, store: &mut Store, text: &str, sort: Option<&str>) -> TermId {
        let kore = self.syntax.lock().unwrap().parse("text", text, sort);
        let kore = kore.unwrap_or_else(|error| panic!("{error}\n{text}"));
        self.engine.definition().parse_term(store, "text", &kore).unwrap()
    }

    fn program(&self, text: &str) -> Program<'_> {
        let mut store = self.store();
        let term = self.parse(&mut store, text, None);
        Program { engine: &self.engine, store, term }
    }

    /// Whether the second program means the same as the first one.
    #[allow(dead_code, reason = "some tests only look at rules")]
    pub fn compare(
        &self,
        original: &str,
        other: &Language,
        proposed: &str,
        facts: Facts,
        loops: &[[i64; 2]],
    ) -> Answer {
        let solver = solver();
        let mut pair = Pair {
            original: self.program(original),
            proposed: other.program(proposed),
            facts,
            matching: loops.iter().map(|&places| Match { places, variables: Ok(vec![]) }).collect(),
            options: options(&solver),
            trusted: Vec::new(),
            refused: None,
        };
        let answer = equivalent(&mut pair, &mut || false)?;
        Ok(self.seen(answer, [&pair.original.store, &pair.proposed.store], other, None))
    }

    #[allow(dead_code, reason = "some tests only look at programs")]
    pub fn rule(&self, before: &str, after: &str, requires: &str) -> Answer {
        let solver = solver();
        let mut store = self.store();
        let parts = [(before, "Code"), (after, "Code"), (requires, "Exps")];
        let parts = parts.map(|(text, sort)| self.parse(&mut store, text, Some(sort)));
        let symbol = self.engine.names().iter().position(|name| name == "ruleCases").unwrap();
        let term = store.app(SymbolId(u32::try_from(symbol).unwrap()), &parts);
        let options = options(&solver);
        let mut rule = Rule {
            engine: &self.engine,
            store,
            term,
            options,
            types: None,
            values: None,
            trusted: BTreeSet::new(),
        };
        let answer = check_rule(&mut rule, &mut || false)?;
        Ok(self.seen(answer, [&rule.store; 2], self, rule.types.zip(rule.values)))
    }

    fn show(&self, store: &Store, term: TermId) -> String {
        self.syntax.lock().unwrap().show(self.engine.definition(), store, term)
    }

    fn seen(
        &self,
        answer: Verdict,
        stores: [&Store; 2],
        other: &Language,
        case: Option<(TermId, TermId)>,
    ) -> Option<Seen> {
        let Verdict::Different(found) = answer else { return None };
        let did = |language: &Language, number: usize| {
            let Did { words, term } = &found.did[number];
            let term = term.map(|term| language.show(stores[number], term));
            [words.clone(), term.unwrap_or_default()].join(" ")
        };
        Some(Seen {
            input: self.show(stores[0], found.input),
            what: found.what.to_string(),
            did: [did(self, 0), did(other, 1)],
            at: found.at,
            case: case.map_or(String::new(), |(types, values)| {
                [self.show(stores[0], types), self.show(stores[0], values)].join(" with ")
            }),
        })
    }
}

fn solver() -> PathBuf {
    std::env::var_os("FERRULE_Z3").map_or_else(|| "z3".into(), PathBuf::from)
}

fn options(solver: &Path) -> Options<'_> {
    let limits = Limits { time: Duration::from_secs(60), ..Limits::default() };
    Options { solver, limits, save_queries: None }
}
