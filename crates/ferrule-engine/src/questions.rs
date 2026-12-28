//! What can be asked of an engine.

use crate::compile::input;
use crate::engine::Engine;
use crate::machine::{End, Machine};
use crate::replay::Replay;
use crate::run::{Input, Interrupted, Limits, Reach, Run, SearchError, Stop};
use crate::unknowns::{Partial, Unknowns};
use ferrule_term::{Store, TermId};
use std::collections::{HashSet, VecDeque};

impl Engine {
    /// The first configuration of a program. A whole configuration is its own start. Functions in
    /// the result are still to be computed.
    pub fn start(
        &self,
        store: &mut Store,
        program: TermId,
        input: Input,
    ) -> Result<TermId, &'static str> {
        let definition = self.definition();
        let top = definition.initializer.map(|initializer| definition.symbol(initializer).result);
        if top == Some(definition.sort_of(store, program)) {
            let given = "a whole configuration already has its input";
            return if input == Input::Text("") { Ok(program) } else { Err(given) };
        }
        let (name, input) = match input {
            // Input and output stay inside the configuration, so nothing can touch the system.
            Input::Text(text) => ("STDIN", store.string(text)),
            Input::Term(_) if !definition.asks_for("INPUT") => {
                return Err("the configuration of this definition has no $INPUT");
            }
            Input::Term(term) => ("INPUT", term),
        };
        let values = [("PGM", program), (name, input), ("IO", store.string("off"))];
        definition.start(store, &values).ok_or("the definition has no configuration")
    }

    /// Computes every function in a term.
    pub fn evaluate(
        &self,
        store: &mut Store,
        term: TermId,
        limits: Limits,
        interrupted: Interrupted,
    ) -> Result<TermId, Stop> {
        let (code, registers) = input(self.definition(), &self.code.ways, store, term);
        Machine::new(self, &self.code, store, limits, interrupted).value(&code, registers)
    }

    /// Applies rewrite rules to a configuration, one after the other, until none fits or `depth`
    /// of them were applied. Functions in the configuration are computed first.
    pub fn run(
        &self,
        store: &mut Store,
        configuration: TermId,
        depth: u64,
        limits: Limits,
        interrupted: Interrupted,
    ) -> Result<Run, Stop> {
        let (code, registers) = input(self.definition(), &self.code.ways, store, configuration);
        let mut machine = Machine::new(self, &self.code, store, limits, interrupted);
        let term = machine.value(&code, registers)?;
        if depth == 0 {
            return Ok(Run { term, steps: 0, finished: false });
        }
        let is_known = !machine.store.has_unknowns(term);
        // Most runs end before that, and preparing a recording takes longer than they do.
        let mut run = machine.go_to(depth.min(Replay::FIRST), term)?;
        if run.finished || run.steps == depth {
            return Ok(run);
        }
        let Some(mut replay) = Replay::new(self, configuration, limits).filter(|_| is_known) else {
            return machine.go_to(depth, run.term);
        };
        while !run.finished && run.steps < depth {
            machine.most_depth = depth;
            run.term = replay.go_on(&mut machine, run.term)?;
            run.steps = machine.depth;
            if run.steps < depth {
                run = machine.go_to(depth.min(replay.next()), run.term)?;
            }
        }
        Ok(run)
    }

    /// Like [`Engine::evaluate`], but with unknown values.
    pub fn evaluate_unknown(
        &self,
        store: &mut Store,
        term: TermId,
        limits: Limits,
        interrupted: Interrupted,
        unknowns: &mut dyn Unknowns,
    ) -> Result<TermId, Stop> {
        let (code, registers) = input(self.definition(), &self.code.ways, store, term);
        let machine = Machine::new(self, &self.code, store, limits, interrupted);
        let mut machine = machine.with_unknowns(unknowns);
        machine.value(&code, registers).map_err(|stop| machine.reason(stop))
    }

    /// Applies rewrite rules to a configuration without functions, until none fits, `depth` of them
    /// were applied, or an unknown value has to be known.
    pub fn explore(
        &self,
        store: &mut Store,
        configuration: TermId,
        depth: u64,
        limits: Limits,
        interrupted: Interrupted,
        unknowns: &mut dyn Unknowns,
    ) -> Result<Partial, Stop> {
        let machine = Machine::new(self, &self.code, store, limits, interrupted);
        machine.with_unknowns(unknowns).explore(configuration, depth)
    }

    /// Every configuration that one rule makes of this one, whichever rule is tried first. None if no
    /// rule fits. It needs a configuration without functions.
    pub fn successors(
        &self,
        store: &mut Store,
        configuration: TermId,
        limits: Limits,
        interrupted: Interrupted,
        unknowns: &mut dyn Unknowns,
    ) -> Result<Vec<TermId>, SearchError> {
        let machine = Machine::new(self, self.every_rule()?, store, limits, interrupted);
        let mut machine = machine.with_unknowns(unknowns);
        match machine.rewrite(configuration) {
            Ok(End::Found(found)) => Ok(found),
            Ok(_) => Ok(Vec::new()),
            Err(stop) => Err(machine.reason(stop).into()),
        }
    }

    /// Follows every rule that fits, and gives every configuration in which that ends, or that is
    /// `reach.depth` steps away.
    // ponytail: a search never throws terms away, so its memory limit ends a very long one; clean
    // up between two configurations if that gets in the way.
    pub fn search(
        &self,
        store: &mut Store,
        configuration: TermId,
        reach: Reach,
        limits: Limits,
        interrupted: Interrupted,
    ) -> Result<Vec<TermId>, SearchError> {
        let start = self.evaluate(store, configuration, limits, interrupted)?;
        let mut machine = Machine::new(self, self.every_rule()?, store, limits, interrupted);
        machine.keep_everything();
        let mut seen = HashSet::from([start]);
        // The nearest ones come first, each with how far away it is.
        let (mut open, mut ends) = (VecDeque::from([(start, 0)]), Vec::new());
        while let Some((configuration, depth)) = open.pop_front() {
            if depth == reach.depth {
                ends.push(configuration);
                continue;
            }
            match machine.rewrite(configuration)? {
                End::Found(found) => {
                    let new = found.into_iter().filter(|&it| seen.insert(it));
                    open.extend(new.map(|it| (it, depth + 1)));
                }
                _ => ends.push(configuration),
            }
            if ends.len() >= reach.endings {
                break;
            }
        }
        Ok(ends)
    }
}
