//! K's test programs, and how to compare every end with the one that the real K has reached.

use crate::common::{LIMITS, folder, read, store};
use ferrule_engine::{Engine, Input, Reach, SearchError, Stop};
use ferrule_term::{Store, TermId, View};
use std::collections::HashSet;

/// One line of `results.txt`: what K did with a program.
pub struct Recorded {
    pub program: String,
    /// How many rewrite rules it applied.
    pub steps: u64,
    /// Whether the program ended by itself after that.
    ended: bool,
    /// From how many configurations the search for every end has gone on, or nothing if it went
    /// everywhere.
    limit: Option<usize>,
    /// How many ends it found.
    ends: usize,
}

fn recorded(language: &str) -> Vec<Recorded> {
    let text = read(&folder(language).join("results.txt"));
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    lines
        .map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [program, steps, ended, limit, ends] = fields[..] else {
                panic!("{language}: {line}")
            };
            Recorded {
                program: program.to_owned(),
                steps: steps.parse().unwrap(),
                ended: ended == "yes",
                limit: limit.parse().ok(),
                ends: ends.parse().unwrap(),
            }
        })
        .collect()
}

/// One program, and the store that its configurations are in.
pub struct Program<'a> {
    pub engine: &'a Engine,
    pub store: Store,
    pub language: &'a str,
    pub recorded: &'a Recorded,
}

impl Program<'_> {
    /// What K has written to one of its files about this program.
    pub fn text(&self, kind: &str) -> String {
        let name = format!("{}.{kind}.kore", self.recorded.program);
        read(&folder(self.language).join("results").join(name))
    }

    /// Reads a configuration and computes the functions in it.
    pub fn configuration(&mut self, kind: &str, text: &str) -> TermId {
        let term = self.engine.definition().parse_term(&mut self.store, kind, text);
        let term = term.unwrap_or_else(|error| panic!("{}: {error}", self.recorded.program));
        let value = self.engine.evaluate(&mut self.store, term, LIMITS, &mut || false);
        value.unwrap_or_else(|stop| self.fail(&stop))
    }

    pub fn fail(&self, stop: &Stop) -> ! {
        let reason = stop.explain(self.engine.definition(), &self.store);
        panic!("{}: {reason}", self.recorded.program)
    }

    pub fn show(&self, term: TermId) -> String {
        self.engine.definition().print(&self.store, term).to_string()
    }

    /// Whether the program ends as in K. If the rules are K's own, in K's order, it also has to get
    /// there in the same number of steps.
    pub fn check(&mut self, in_ks_order: bool) {
        let Recorded { program, steps, ended, .. } = self.recorded;
        let start = self.configuration("start", &self.text("start"));
        let end = self.configuration("end", &self.text("end"));
        self.compare_search(start);
        // Some programs with threads can also go on for ever. One step more than K took is enough
        // to see whether ours ends in the same place.
        let depth = if *ended { steps + 1 } else { *steps };
        let run = self.engine.run(&mut self.store, start, depth, LIMITS, &mut || false);
        let run = run.unwrap_or_else(|stop| self.fail(&stop));
        if run.term == end {
            let same_way = (run.steps, run.finished) == (*steps, *ended);
            assert!(same_way || !in_ks_order, "{program} takes another way");
        } else {
            // Where several rules apply, a program can go several ways. If K has picked another one,
            // it must be possible.
            self.follow(start, end, run.term);
        }
    }

    /// Goes K's way, from one recorded configuration to the next.
    fn follow(&mut self, start: TermId, end: TermId, ours: TermId) {
        // Only the long ways were recorded piece by piece.
        let way = format!("results/{}.way.kore", self.recorded.program);
        let mut on_the_way = Vec::new();
        if folder(self.language).join(way).exists() {
            on_the_way = self.lines("way");
        }
        on_the_way.push(end);
        let mut here = start;
        for next in on_the_way {
            if !self.reaches(here, next) {
                let program = &self.recorded.program;
                assert_eq!(self.show(ours), self.show(next), "{program} can't get where K was");
            }
            here = next;
        }
    }

    /// The configurations in one of K's files, one on each line.
    fn lines(&mut self, kind: &str) -> Vec<TermId> {
        self.text(kind).lines().map(|line| self.configuration(kind, line)).collect()
    }

    /// Searches as far as K did, and compares what both have found.
    fn compare_search(&mut self, start: TermId) {
        let Recorded { program, limit, ends, .. } = self.recorded;
        let theirs: HashSet<TermId> = self.lines("ends").into_iter().collect();
        assert_eq!(theirs.len(), *ends, "{program}: the recorded ends");
        match *limit {
            Some(most) => self.compare_limited_search(start, &theirs, most),
            None => assert_eq!(self.steps(start, u64::MAX), theirs, "{program}: its ends"),
        }
    }

    /// K's limited search stops when it has gone on from `most` configurations, the nearest ones
    /// first. What it has then is at one distance, or at two if it was in between.
    fn compare_limited_search(&mut self, start: TermId, theirs: &HashSet<TermId>, most: usize) {
        let program = &self.recorded.program;
        let (mut before, mut levels) = (0, Vec::new());
        self.explore(start, |level| {
            levels.push(level.clone());
            let enough = before > most;
            before += level.len();
            enough
        });
        let [earlier @ .., here, further] = &levels[..] else { panic!("{program} ends early") };
        if earlier.iter().map(HashSet::len).sum::<usize>() == most {
            assert_eq!(here, theirs, "{program}: what K has reached");
        }
        let known = |found| here.contains(found) || further.contains(found);
        assert!(theirs.iter().all(known), "{program}: K has found something that we haven't");
    }

    /// Whether a configuration can be reached in no more steps than K's whole run took.
    fn reaches(&mut self, start: TermId, goal: TermId) -> bool {
        let (mut found, mut distance) = (false, 0);
        let most = self.recorded.steps;
        self.explore(start, |level| {
            found = level.contains(&goal);
            distance += 1;
            found || distance > most
        });
        found
    }

    /// Goes through everything that can be reached, one distance after the other, until `enough`
    /// says so.
    fn explore(&mut self, start: TermId, mut enough: impl FnMut(&HashSet<TermId>) -> bool) {
        let mut seen = HashSet::from([start]);
        let mut level = seen.clone();
        while !level.is_empty() && !enough(&level) {
            let mut next = HashSet::new();
            for configuration in level {
                let found = self.steps(configuration, 1).into_iter();
                next.extend(found.filter(|&configuration| seen.insert(configuration)));
            }
            level = next;
        }
    }

    /// The configurations that are `depth` steps away, and those where a shorter way ends.
    fn steps(&mut self, start: TermId, depth: u64) -> HashSet<TermId> {
        let reach = Reach { depth, ..Reach::default() };
        match self.engine.search(&mut self.store, start, reach, LIMITS, &mut || false) {
            Ok(found) => found.into_iter().collect(),
            Err(SearchError::Refusal(refusal)) => panic!("{refusal}"),
            Err(SearchError::Stop(stop)) => self.fail(&stop),
        }
    }

    /// The first configuration also comes from the definition's own initializer.
    pub fn check_initializer(&mut self) {
        let theirs = self.configuration("start", &self.text("start"));
        let program = first_of_k_cell(self.engine, &self.store, theirs);
        self.check_start(program);
    }

    /// The program and its input give the first configuration that K has recorded.
    pub fn check_start(&mut self, program: TermId) {
        let theirs = self.configuration("start", &self.text("start"));
        let name = format!("{}.in", self.recorded.program);
        let input = folder(self.language).join("programs").join(&name);
        let input = if input.exists() { read(&input) } else { String::new() };
        // K's `krun` always ends the input with one line feed.
        let input = input.trim_end().to_owned() + "\n";
        let ours = self.engine.start(&mut self.store, program, Input::Text(&input)).unwrap();
        let ours = self.engine.evaluate(&mut self.store, ours, LIMITS, &mut || false);
        let ours = ours.unwrap_or_else(|stop| self.fail(&stop));
        assert_eq!(self.show(ours), self.show(theirs), "{name}");
    }
}

/// The program is the first thing in the `k` cell.
fn first_of_k_cell(engine: &Engine, store: &Store, start: TermId) -> TermId {
    let cell = engine.definition().find_symbol("Lbl'-LT-'k'-GT-'{}").expect("there is a k cell");
    let mut pending = vec![start];
    while let Some(term) = pending.pop() {
        match store.view(term) {
            View::App { symbol, args } if symbol == cell => return store.parts(args[0])[0],
            _ => pending.extend(store.parts(term)),
        }
    }
    panic!("there is no k cell")
}

/// Goes through every recorded program of a language.
pub fn check_language(engine: &Engine, language: &str, mut check: impl FnMut(&mut Program)) {
    let programs = recorded(language);
    assert!(!programs.is_empty(), "{language} has no programs");
    for recorded in &programs {
        check(&mut Program { engine, store: store(engine), language, recorded });
        println!("{language}/{}: {} steps", recorded.program, recorded.steps);
    }
}
