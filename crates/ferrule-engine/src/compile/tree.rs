//! Compiles rules to a decision tree.
//!
//! The compiler keeps a row for each rule that may still fit, in the order in which the rules are
//! tried. In each round it takes an open check of the first row, writes an instruction for it, and
//! goes on separately for each outcome with what every row learns from it. So no part of a term is
//! looked at twice, however many rules mention it.

use super::condition::Candidate;
use super::learn::Rules;
use super::rows::{Check, Entries, Fact, Found, Row, Source, register_of};
use super::{Compiler, Goal, Refusal};
use crate::code::{Function, Instruction, Pc, Register, Table};
use crate::parts::{number, variables};
use ferrule_kore::Rule;
use ferrule_term::{SortId, SymbolId, TermId, View};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

pub(super) struct Tree<'c, 'd> {
    compiler: &'c mut Compiler<'d>,
    rules: Rules<'d>,
    goal: Goal,
    /// The code for each table of rows that came up before, and where it goes on when none fits.
    known: HashMap<(Rows, Pc), Pc>,
    /// The code of a right side, for each way in which its variables were found.
    right_sides: HashMap<(usize, Found), Pc>,
    /// So many of the first registers are still needed when no row fits.
    kept: u32,
    /// How many registers the function needs.
    registers: u32,
}

type Rows = Vec<Rc<Row>>;

/// When less than this many bytes of the stack are left, it grows by so many more.
const STACK_LEFT: usize = 64 << 10;
const STACK_MORE: usize = 1 << 20;

/// Where to go on if a decision says yes, and if it says no.
type Branches = (Pc, Pc);

impl<'c, 'd> Tree<'c, 'd> {
    /// Compiles rules that all have the same symbol on the left. The sorts are those of the places
    /// that the first registers hold, and `none_fits` is what happens when no rule does.
    pub(super) fn compile(
        compiler: &'c mut Compiler<'d>,
        mut rules: Vec<&'d Rule>,
        goal: Goal,
        sorts: &[SortId],
        none_fits: Instruction,
    ) -> Result<Function, Refusal> {
        rules.sort_by_key(|rule| rule.priority);
        let arguments = number(sorts.len());
        let definition = compiler.definition;
        let candidate = |rule| Candidate::new(definition, &compiler.sort_tests, rule);
        let mut tree = Tree {
            rules: Rules { definition, rules: rules.into_iter().map(candidate).collect() },
            compiler,
            goal,
            known: HashMap::new(),
            right_sides: HashMap::new(),
            kept: arguments,
            registers: arguments,
        };
        let rows = tree.first_rows(sorts)?;
        let none_fits = tree.compiler.emit(none_fits);
        let start = tree.rows(rows, none_fits)?;
        Ok(Function { start, registers: tree.registers })
    }

    /// A row for each rule, as long as nothing is known.
    fn first_rows(&self, sorts: &[SortId]) -> Result<Rows, Refusal> {
        let mut rows = Vec::new();
        for (index, candidate) in self.rules.rules.iter().enumerate() {
            let left = candidate.rule.left;
            let patterns = match (self.goal, self.rules.view(left)) {
                (Goal::Function, View::App { args, .. }) => args.to_vec(),
                _ => self.compiler.parts(left),
            };
            let mut row = Row { rule: index, open: Vec::new(), found: Vec::new() };
            for ((term, pattern), &sort) in (0..).zip(patterns).zip(sorts) {
                self.rules.expect(&mut row, term, pattern, sort)?;
            }
            rows.push(Rc::new(row));
        }
        Ok(rows)
    }

    /// Compiles a table of rows. `fail` is where to go on when no row fits.
    fn rows(&mut self, rows: Rows, fail: Pc) -> Result<Pc, Refusal> {
        if rows.is_empty() {
            return Ok(fail);
        }
        let key = (rows, fail);
        if let Some(&start) = self.known.get(&key) {
            return Ok(start);
        }
        // The first free register depends only on the rows. So when a rule fails late, the others
        // go on with the code that they have for its earlier failures.
        let next = key.0.iter().map(|row| row.registers()).max().unwrap_or(0).max(self.kept);
        self.registers = self.registers.max(next);
        // Many rules make a deep tree, and the thread that asks for it may have a small stack.
        let start =
            stacker::maybe_grow(STACK_LEFT, STACK_MORE, || match self.choose_check(&key.0) {
                None => self.fits(&key.0, fail),
                Some(check) => self.check(&key.0, &check, next, fail),
            })?;
        self.known.insert(key, start);
        Ok(start)
    }

    /// The open check of the first row that tells most, or nothing if all of them are done.
    fn choose_check(&self, rows: &Rows) -> Option<Check> {
        let first = &rows[0];
        let others = |check: &Check| {
            let shares = |row: &&Rc<Row>| row.open.iter().any(|open| open.is_like(check));
            rows.len() - rows.iter().filter(shares).count()
        };
        let cost = |check: &Check| match check {
            // Trying every entry is the last resort if the key may become known on the way.
            Check::Entries(entries)
                if self.must_choose(first, entries) && self.rules.may_wait(first, entries) =>
            {
                (true, 0)
            }
            // Whatever many rows want to know is asked once for all of them.
            _ => (false, others(check)),
        };
        first.open.iter().min_by_key(|check| cost(check)).cloned()
    }

    /// Whether the entries that a pattern still wants all have keys that aren't known.
    fn must_choose(&self, row: &Row, entries: &Entries) -> bool {
        !entries.entries.is_empty() && self.rules.ready(row, entries).is_none()
    }

    fn check(
        &mut self,
        rows: &Rows,
        check: &Check,
        next: Register,
        fail: Pc,
    ) -> Result<Pc, Refusal> {
        match check {
            &Check::Pattern(term, pattern) => self.pattern(rows, term, pattern, next, fail),
            &Check::Sort(term, sort, _) => self.sort(rows, term, sort, fail),
            &Check::Same(a, b, _) => self.same(rows, (a, b), fail),
            Check::Entries(entries) if self.must_choose(&rows[0], entries) => {
                self.choose(rows, entries.map, next, fail)
            }
            Check::Entries(entries) => match self.rules.ready(&rows[0], entries) {
                Some(place) => {
                    self.lookup(rows, entries.map, entries.entries[place].key, next, fail)
                }
                None => self.size(rows, entries, fail),
            },
        }
    }

    fn pattern(
        &mut self,
        rows: &Rows,
        term: Register,
        pattern: TermId,
        next: Register,
        fail: Pc,
    ) -> Result<Pc, Refusal> {
        match self.rules.view(pattern) {
            View::App { symbol, .. } => match self.rules.collection(symbol) {
                None => self.symbols(rows, term, next, fail),
                Some(symbols) => {
                    let shape = self.rules.list_pattern(&rows[0], pattern, symbols)?.shape();
                    self.fill(next + u32::from(shape.front) + u32::from(shape.back));
                    let facts = [Fact::HasItems(term, shape, next), Fact::LacksItems(term, shape)];
                    let (then, otherwise) = self.branch(rows, facts, fail)?;
                    let items = Instruction::Items { list: term, shape, to: next, then, otherwise };
                    Ok(self.compiler.emit(items))
                }
            },
            View::Unknown { sort, .. } => self.sort(rows, term, sort, fail),
            _ => self.values(rows, term, fail),
        }
    }

    fn sort(&mut self, rows: &Rows, term: Register, sort: SortId, fail: Pc) -> Result<Pc, Refusal> {
        let facts = [true, false].map(|has| Fact::HasSort(term, sort, has));
        let (then, otherwise) = self.branch(rows, facts, fail)?;
        Ok(self.compiler.emit(Instruction::Sort { term, sort, then, otherwise }))
    }

    fn same(&mut self, rows: &Rows, (a, b): (Register, Register), fail: Pc) -> Result<Pc, Refusal> {
        let facts = [true, false].map(|same| Fact::AreSame(a, b, same));
        let (then, otherwise) = self.branch(rows, facts, fail)?;
        Ok(self.compiler.emit(Instruction::Same { a, b, then, otherwise }))
    }

    /// Asks whether a map or a set has only the entries that were taken out of it.
    fn size(&mut self, rows: &Rows, entries: &Entries, fail: Pc) -> Result<Pc, Refusal> {
        let (map, size) = (entries.map, number(entries.taken.len()));
        let facts = [true, false].map(|has| Fact::HasSize(map, size, has));
        let (then, otherwise) = self.branch(rows, facts, fail)?;
        Ok(self.compiler.emit(Instruction::Size { map, size, then, otherwise }))
    }

    /// Notes that an instruction fills the registers before `end`, whether or not a row uses them.
    fn fill(&mut self, end: Register) {
        self.registers = self.registers.max(end);
    }

    /// Compiles what every row learns from a fact.
    fn learn(&mut self, rows: &Rows, fact: Fact, fail: Pc) -> Result<Pc, Refusal> {
        let mut left = Vec::new();
        for row in rows {
            left.extend(self.rules.update(row, fact)?);
        }
        self.rows(left, fail)
    }

    /// Compiles both outcomes of a decision.
    fn branch(&mut self, rows: &Rows, [yes, no]: [Fact; 2], fail: Pc) -> Result<Branches, Refusal> {
        Ok((self.learn(rows, yes, fail)?, self.learn(rows, no, fail)?))
    }

    /// Goes on separately for each symbol that a pattern wants in this place.
    fn symbols(
        &mut self,
        rows: &Rows,
        term: Register,
        next: Register,
        fail: Pc,
    ) -> Result<Pc, Refusal> {
        let mut wanted: BTreeSet<SymbolId> = self.wanted(rows, term, |pattern| match pattern {
            (View::App { symbol, .. }, _) if self.rules.collection(symbol).is_none() => {
                Some(symbol)
            }
            _ => None,
        });
        for symbol in wanted.clone() {
            wanted.extend(&self.rules.definition.symbol(symbol).overloads);
        }
        let otherwise = self.learn(rows, Fact::IsNoneOf(term, &wanted), fail)?;
        let mut targets = Vec::new();
        for &symbol in &wanted {
            self.fill(next + number(self.rules.definition.symbol(symbol).args.len()));
            targets.push((symbol, self.learn(rows, Fact::IsSymbol(term, symbol, next), fail)?));
        }
        if let [(symbol, then)] = targets[..] {
            let one = Instruction::OneSymbol { term, symbol, to: next, then, otherwise };
            return Ok(self.compiler.emit(one));
        }
        let (first, last) = (targets[0].0.0, targets[targets.len() - 1].0.0);
        let mut places = vec![0; (last - first) as usize + 1];
        for (symbol, then) in targets {
            places[(symbol.0 - first) as usize] = then;
        }
        let table = self.compiler.add_table(Table::Symbols(first, places));
        Ok(self.compiler.emit(Instruction::Symbol { term, table, to: next, otherwise }))
    }

    /// Goes on separately for each value that a pattern wants in this place.
    fn values(&mut self, rows: &Rows, term: Register, fail: Pc) -> Result<Pc, Refusal> {
        let wanted: BTreeSet<TermId> = self.wanted(rows, term, |pattern| match pattern {
            (View::App { .. } | View::Unknown { .. }, _) => None,
            (_, value) => Some(value),
        });
        let otherwise = self.learn(rows, Fact::IsNoValueOf(term, &wanted), fail)?;
        let mut targets = Vec::new();
        for &value in &wanted {
            targets.push((value, self.learn(rows, Fact::IsValue(term, value), fail)?));
        }
        let table = self.compiler.add_table(Table::Values(targets));
        Ok(self.compiler.emit(Instruction::Value { term, table, otherwise }))
    }

    /// What the patterns for one place want, as far as `pick` is interested in it.
    fn wanted<T: Ord>(
        &self,
        rows: &Rows,
        term: Register,
        pick: impl Fn((View, TermId)) -> Option<T>,
    ) -> BTreeSet<T> {
        let open = rows.iter().flat_map(|row| &row.open);
        let patterns = open.filter_map(|check| match *check {
            Check::Pattern(place, pattern) if place == term => Some(pattern),
            _ => None,
        });
        patterns.filter_map(|pattern| pick((self.rules.view(pattern), pattern))).collect()
    }

    /// Looks up a key whose value is known.
    fn lookup(
        &mut self,
        rows: &Rows,
        map: Register,
        pattern: TermId,
        next: Register,
        fail: Pc,
    ) -> Result<Pc, Refusal> {
        let Some(key) = register_of(&rows[0], pattern) else {
            return self.build_key(rows, map, pattern, next, fail);
        };
        self.fill(next + 1);
        let facts = [Fact::HasKey(map, key, next), Fact::LacksKey(map, key)];
        let (then, otherwise) = self.branch(rows, facts, fail)?;
        Ok(self.compiler.emit(Instruction::Lookup { map, key, to: next, then, otherwise }))
    }

    /// Builds a key before it looks it up. Afterwards it is in a register, like any other part.
    fn build_key(
        &mut self,
        rows: &Rows,
        map: Register,
        pattern: TermId,
        next: Register,
        fail: Pc,
    ) -> Result<Pc, Refusal> {
        let variables = variables(self.rules.definition, pattern);
        let source = |row: &Row, part| {
            row.found.iter().find(|(known, _)| *known == part).map(|(_, source)| source.clone())
        };
        let first = &rows[0];
        let mut with_key = Vec::new();
        for row in rows {
            // The other rows only know the key if their variables are in the same places.
            let same = |&part: &TermId| source(row, part) == source(first, part);
            let mut row = Rc::clone(row);
            if variables.iter().all(same) {
                Rc::make_mut(&mut row).found.push((pattern, Source::Register(next)));
            }
            with_key.push(row);
        }
        let decision = self.lookup(&with_key, map, pattern, next + 1, fail)?;
        let start = self.compiler.position();
        self.expression(first, pattern)?;
        self.compiler.emit(Instruction::Store { to: next });
        self.compiler.emit(Instruction::Jump { to: decision });
        Ok(start)
    }

    /// Tries every entry of a map or a set, because the key that a pattern wants isn't known. This
    /// is only done for rules with the same priority: all entries come before the next priority.
    fn choose(
        &mut self,
        rows: &Rows,
        map: Register,
        next: Register,
        fail: Pc,
    ) -> Result<Pc, Refusal> {
        let priority = self.rule(&rows[0]).priority;
        let (mut tried, mut others) = (Vec::new(), Vec::new());
        for row in rows {
            let place = row.open.iter().position(|check| match check {
                Check::Entries(entries) => entries.map == map && self.must_choose(row, entries),
                _ => false,
            });
            let Some(place) = place.filter(|_| self.rule(row).priority == priority) else {
                others.push(Rc::clone(row));
                continue;
            };
            let mut row = Row::clone(row);
            let Check::Entries(entries) = row.open.remove(place) else {
                unreachable!("it was just found")
            };
            self.rules.take(&mut row, &entries, 0, (next, next + 1))?;
            tried.push(Rc::new(row));
        }
        let otherwise = self.rows(others, fail)?;
        let again = self.compiler.emit(Instruction::Next);
        // Every round needs what was found before the first one.
        let kept = std::mem::replace(&mut self.kept, next + 2);
        let then = self.rows(tried, again)?;
        self.kept = kept;
        Ok(self.compiler.emit(Instruction::Choose { map, to: next, then, otherwise }))
    }

    fn rule(&self, row: &Row) -> &'d Rule {
        self.rules.rules[row.rule].rule
    }

    fn expression(&mut self, row: &Row, term: TermId) -> Result<(), Refusal> {
        let written = self.compiler.expression(term, &row.found);
        written.map_err(|message| self.rules.refuse(row, &message))
    }

    /// The left side of the first rule fits. What is left is its side condition.
    fn fits(&mut self, rows: &Rows, fail: Pc) -> Result<Pc, Refusal> {
        let row = &rows[0];
        let all = self.goal == Goal::AllSteps;
        let conditional = !self.rules.rules[row.rule].conditions.is_empty();
        let rest = if all || conditional { self.rows(rows[1..].to_vec(), fail)? } else { fail };
        let key = (row.rule, row.found.clone());
        let known = self.right_sides.get(&key).copied();
        if let Some(to) = known.filter(|_| !all && !conditional) {
            return Ok(to);
        }
        let start = self.compiler.position();
        if all {
            self.compiler.emit(Instruction::Priority { priority: self.rule(row).priority });
        }
        self.conditions(row, rest)?;
        if let Some(to) = known.filter(|_| !all) {
            self.compiler.emit(Instruction::Jump { to });
            return Ok(start);
        }
        let right = self.right_side(row, rest)?;
        self.right_sides.insert(key, right);
        Ok(start)
    }

    /// Goes on at `rest` unless every condition of the rule holds.
    fn conditions(&mut self, row: &Row, rest: Pc) -> Result<(), Refusal> {
        for condition in self.rules.rules[row.rule].conditions.clone() {
            self.expression(row, condition)?;
            self.compiler.emit(Instruction::JumpUnless { otherwise: rest });
        }
        Ok(())
    }

    /// Builds what the rule gives. A search goes on at `rest` afterwards.
    fn right_side(&mut self, row: &Row, rest: Pc) -> Result<Pc, Refusal> {
        let right = self.rule(row).right;
        let (parts, end) = match self.goal {
            Goal::Function => (vec![right], Instruction::Return),
            Goal::Step => (self.compiler.parts(right), Instruction::Step),
            Goal::AllSteps => (self.compiler.parts(right), Instruction::Found { then: rest }),
        };
        let start = self.compiler.emit(Instruction::Chosen);
        for part in parts {
            self.expression(row, part)?;
        }
        self.compiler.emit(end);
        self.compiler.mark_tail_calls(start);
        Ok(start)
    }
}
