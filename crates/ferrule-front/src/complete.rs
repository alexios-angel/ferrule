//! Fills in what a rule doesn't say about the configuration.
//!
//! A rule mentions only the cells that it needs. Here it gets the cells around them, and a variable
//! for each cell that stays as it is.

use crate::cells::{Cells, Collection, Count};
use crate::language::{Language, SortId};
use crate::term::{CellId, Term};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The left and the right side of a rule. A cell can be mentioned on one of them or on both.
type Sides = [bool; 2];
const BOTH: Sides = [true, true];

#[derive(Clone)]
struct Mention {
    term: Term,
    sides: Sides,
}

pub(crate) struct Completer<'c> {
    language: &'c Language,
    cells: &'c Cells,
    /// The number of variables that were made for what isn't mentioned.
    count: usize,
    /// For each variable that stands for cells: the cell that they are in, and which they are.
    bags: HashMap<Arc<str>, (CellId, Vec<CellId>)>,
}

type Result<T> = std::result::Result<T, String>;

/// Gives a rule the whole configuration.
pub(crate) fn complete(language: &Language, cells: &Cells, body: Term) -> Result<Term> {
    let mut completer = Completer { language, cells, count: 0, bags: HashMap::new() };
    let mut mentions = Vec::new();
    collect(body, BOTH, &mut mentions);
    let is_cell = |mention: &Mention| matches!(mention.term, Term::Cell(..));
    let mut mentions = if mentions.iter().any(is_cell) {
        mentions
    } else {
        // Without any cell, the rule is about the start of the computation.
        let k = cells.find("k").ok_or("there is no cell <k> for this rule")?;
        let body = join(mentions);
        vec![Mention { term: Term::Cell(k, [false, true], Box::new(body)), sides: BOTH }]
    };
    let fresh = completer.fresh(&mut mentions)?;
    let args = completer.children(Cells::TOP, mentions, BOTH, true)?;
    let term = Term::Apply(cells.cell(Cells::TOP).symbol, SortId::K, args);
    completer.replace_bags(fresh.into_iter().fold(term, |term, (name, value)| {
        term.replace(&|other, _| (*other == *name).then(|| value.clone()))
    }))
}

/// Completes the cells that stand in other terms, such as in the arguments of a function.
pub(crate) fn complete_inside(language: &Language, cells: &Cells, term: Term) -> Result<Term> {
    let mut completer = Completer { language, cells, count: 0, bags: HashMap::new() };
    let term = completer.inside(term, BOTH)?;
    completer.replace_bags(term)
}

/// Splits what stands side by side, and both sides of each step.
fn collect(term: Term, sides: Sides, found: &mut Vec<Mention>) {
    match term {
        Term::Cells(cells) => cells.into_iter().for_each(|cell| collect(cell, sides, found)),
        Term::Rewrite(left, right) => {
            collect(*left, [sides[0], false], found);
            collect(*right, [false, sides[1]], found);
        }
        term => found.push(Mention { term, sides }),
    }
}

/// The opposite of [`collect`], for a rule without cells.
fn join(mentions: Vec<Mention>) -> Term {
    let side = |index: usize| {
        let of_side = mentions.iter().filter(|mention| mention.sides[index]);
        let mut terms: Vec<Term> = of_side.map(|mention| mention.term.clone()).collect();
        if terms.len() == 1 { terms.remove(0) } else { Term::Sequence(Vec::new()) }
    };
    Term::rewrite(side(0), side(1))
}

impl Completer<'_> {
    fn name(&self, cell: CellId) -> &str {
        &self.cells.cell(cell).name
    }

    /// A new variable for what stays the same.
    fn rest(&mut self, sort: SortId) -> Term {
        self.count += 1;
        Term::Variable(format!("Rest{}", self.count).into(), sort)
    }

    /// Finds the variables such as `!X`, which stand for values that were never used. They come
    /// from a counter, which is a cell of its own.
    fn fresh(&self, mentions: &mut Vec<Mention>) -> Result<Vec<(Arc<str>, Term)>> {
        let names = fresh_names(mentions);
        if names.is_empty() {
            return Ok(Vec::new());
        }
        let plus = self.language.find_symbol("_+Int_").ok_or("the module INT is missing")?;
        let int = self.language.symbol(plus).result;
        let counter = Term::Variable("Fresh".into(), int);
        let add = |number: usize| {
            let number = Term::Token(int, number.to_string());
            Term::Apply(plus, SortId::K, vec![counter.clone(), number])
        };
        let step = Box::new(Term::rewrite(counter.clone(), add(names.len())));
        let cell = self.cells.find("generatedCounter").expect("every configuration has it");
        mentions.push(Mention { term: Term::Cell(cell, [false; 2], step), sides: BOTH });
        let names = names.into_iter().enumerate();
        names.map(|(index, name)| self.new_value(name, add(index))).collect()
    }

    /// What makes the value of a variable such as `!X` from a number.
    fn new_value(
        &self,
        (name, sort): (Arc<str>, SortId),
        number: Term,
    ) -> Result<(Arc<str>, Term)> {
        let Some(generator) = self.language.generator(sort) else {
            let sort = self.language.sort_name(sort);
            return Err(format!("nothing makes new values of the sort {sort} for '{name}'"));
        };
        Ok((name, Term::Apply(generator, SortId::K, vec![number])))
    }

    /// What a cell holds, with a term for each cell in it.
    fn children(
        &mut self,
        parent: CellId,
        mentions: Vec<Mention>,
        sides: Sides,
        dots: bool,
    ) -> Result<Vec<Term>> {
        let children = self.cells.cell(parent).children.clone();
        let mut bags: [Option<Arc<str>>; 2] = [None, None];
        let mut by_child: Vec<Vec<Mention>> = vec![Vec::new(); children.len()];
        for mention in mentions {
            match mention.term {
                Term::Cell(cell, _, _) => by_child[self.position(parent, cell)?].push(mention),
                Term::Variable(ref name, _) => {
                    self.set_bag(parent, &mut bags, name, mention.sides)?
                }
                _ => return Err(format!("only cells can stand in <{}>", self.name(parent))),
            }
        }
        let children: Vec<_> = children.into_iter().zip(by_child).collect();
        for (side, bag) in bags.iter().enumerate() {
            let Some(bag) = bag else { continue };
            let covered = children.iter().filter(|(_, own)| !own.iter().any(|m| m.sides[side]));
            self.cover(parent, bag, covered.map(|(child, _)| *child).collect())?;
        }
        let context = Context { parent, sides, bags, dots };
        children.into_iter().map(|(child, own)| self.child(&context, child, own)).collect()
    }

    /// In which child of a cell another one is.
    fn position(&self, parent: CellId, cell: CellId) -> Result<usize> {
        let child = self.cells.towards(parent, cell);
        let index = self.cells.cell(parent).children.iter().position(|&id| Some(id) == child);
        index.ok_or_else(|| {
            format!("the cell <{}> isn't in <{}>", self.name(cell), self.name(parent))
        })
    }

    /// Notes that a variable stands for the cells that a side doesn't mention.
    fn set_bag(
        &self,
        parent: CellId,
        bags: &mut [Option<Arc<str>>; 2],
        name: &Arc<str>,
        sides: Sides,
    ) -> Result<()> {
        for (bag, _) in bags.iter_mut().zip(sides).filter(|(_, is_there)| *is_there) {
            if bag.replace(name.clone()).is_some() {
                return Err(format!("two variables stand for the rest of <{}>", self.name(parent)));
            }
        }
        Ok(())
    }

    /// Remembers which cells a variable stands for, which has to be the same everywhere.
    fn cover(&mut self, parent: CellId, bag: &Arc<str>, covered: Vec<CellId>) -> Result<()> {
        let known = self.bags.entry(bag.clone()).or_insert((parent, covered.clone()));
        if *known == (parent, covered) {
            Ok(())
        } else {
            Err(format!("the variable '{bag}' stands for different cells"))
        }
    }

    fn child(&mut self, context: &Context, child: CellId, mentions: Vec<Mention>) -> Result<Term> {
        let own = self.wrap(context, child, mentions)?;
        if let Count::Many(collection) = self.cells.cell(child).count {
            return self.many(context, child, collection, own);
        }
        if let [Mention { term, sides }] = &own[..]
            && *sides == context.sides
        {
            return self.cell(term.clone(), *sides);
        }
        let rest = if context.dots && own.is_empty() {
            Some(self.rest(self.cells.cell(child).sort))
        } else {
            None
        };
        let left = self.only(child, &own, 0)?;
        let right = self.only(child, &own, 1)?;
        let side = |index: usize, found: Option<Term>| match found {
            Some(term) => Ok(term),
            None => self.absent(context, child, index, rest.clone()),
        };
        match context.sides {
            [true, false] => side(0, left),
            [false, true] => side(1, right),
            _ => Ok(Term::rewrite(side(0, left)?, side(1, right)?)),
        }
    }

    /// The cell that a rule mentions on one side, if it does.
    fn only(&mut self, child: CellId, own: &[Mention], side: usize) -> Result<Option<Term>> {
        let mut mentions = own.iter().filter(|mention| mention.sides[side]);
        let Some(first) = mentions.next() else { return Ok(None) };
        if mentions.next().is_some() {
            return Err(format!("the cell <{}> is there twice", self.name(child)));
        }
        self.cell(first.term.clone(), first.sides).map(Some)
    }

    /// Where a rule mentions only cells that are deeper in a child, puts them into that child.
    fn wrap(
        &self,
        context: &Context,
        child: CellId,
        mentions: Vec<Mention>,
    ) -> Result<Vec<Mention>> {
        let is_own =
            |mention: &Mention| matches!(mention.term, Term::Cell(cell, _, _) if cell == child);
        let (mut own, deeper): (Vec<_>, Vec<_>) = mentions.into_iter().partition(is_own);
        if deeper.is_empty() {
            return Ok(own);
        }
        let one_sided = |mention: Mention| match mention.sides {
            [true, true] => mention.term,
            [true, false] => Term::rewrite(mention.term, Term::Cells(Vec::new())),
            _ => Term::rewrite(Term::Cells(Vec::new()), mention.term),
        };
        for group in self.groups(child, deeper)? {
            let cells = Term::Cells(group.into_iter().map(one_sided).collect());
            let term = Term::Cell(child, BOTH, Box::new(cells));
            own.push(Mention { term, sides: context.sides });
        }
        Ok(own)
    }

    /// What stands on one side for a cell that isn't mentioned there.
    fn absent(
        &self,
        context: &Context,
        child: CellId,
        side: usize,
        rest: Option<Term>,
    ) -> Result<Term> {
        let cell = self.cells.cell(child);
        if let Some(bag) = &context.bags[side] {
            return Ok(self.in_bag(bag, child));
        }
        let is_new = context.sides == [false, true];
        if let Some(rest) = rest
            && !is_new
        {
            return Ok(rest);
        }
        match cell.count {
            Count::Many(Collection { unit: symbol, .. }) | Count::Optional(symbol) => {
                Ok(Term::Apply(symbol, SortId::K, Vec::new()))
            }
            Count::One if is_new && !cell.needs_input => {
                Ok(Term::Apply(cell.init, SortId::K, Vec::new()))
            }
            Count::One => {
                let [cell, parent] = [child, context.parent].map(|cell| self.name(cell));
                Err(format!("<{parent}> has no '...', and its cell <{cell}> isn't mentioned"))
            }
        }
    }

    /// The part of a variable for cells that is about one of them.
    fn in_bag(&self, bag: &str, child: CellId) -> Term {
        let name = format!("{bag}_{}", self.name(child));
        Term::Variable(name.into(), self.cells.held_sort(child))
    }

    /// Sorts out in which copy of a cell each mention is, if there can be several.
    fn groups(&self, child: CellId, mentions: Vec<Mention>) -> Result<Vec<Vec<Mention>>> {
        let id = |mention: &Mention| match mention.term {
            Term::Cell(cell, _, _) => cell,
            _ => unreachable!("only cells are mentioned here"),
        };
        if !matches!(self.cells.cell(child).count, Count::Many(_)) {
            return Ok(vec![mentions]);
        }
        let conflicts = |group: &Vec<Mention>, mention: &Mention| {
            let same = group.iter().filter(|other| id(other) == id(mention));
            let mut same = same.map(|other| other.sides);
            !self.is_repeated(child, id(mention))
                && same.any(|sides| (0..2).any(|side| sides[side] && mention.sides[side]))
        };
        let mut groups: Vec<Vec<Mention>> = Vec::new();
        for mention in mentions {
            match groups.iter_mut().find(|group| !conflicts(group, &mention)) {
                Some(group) => group.push(mention),
                None => groups.push(vec![mention]),
            }
        }
        let total: usize = groups.iter().map(Vec::len).sum();
        if groups.len() > 1 && total > groups.len() {
            let name = self.name(child);
            return Err(format!("say with <{name}> which of these cells belong together"));
        }
        Ok(groups)
    }

    /// Whether one parent can hold several of a cell, directly or further in.
    fn is_repeated(&self, parent: CellId, mut cell: CellId) -> bool {
        while cell != parent {
            if matches!(self.cells.cell(cell).count, Count::Many(_)) {
                return true;
            }
            let Some(next) = self.cells.cell(cell).parent else { return false };
            cell = next;
        }
        false
    }

    /// Several cells of a kind, and the rest of them.
    fn many(
        &mut self,
        context: &Context,
        child: CellId,
        collection: Collection,
        mentions: Vec<Mention>,
    ) -> Result<Term> {
        let unit = Term::Apply(collection.unit, SortId::K, Vec::new());
        let mut parts = Vec::new();
        for Mention { term, sides } in mentions {
            let item = self.item(collection, term, sides)?;
            parts.push(match sides {
                _ if sides == context.sides => item,
                [true, false] => Term::rewrite(item, unit.clone()),
                _ => Term::rewrite(unit.clone(), item),
            });
        }
        let rest = context.dots.then(|| self.rest(collection.sort));
        let [left, right] = [0, 1].map(|side| self.absent(context, child, side, rest.clone()));
        let rest = Term::rewrite(left?, right?);
        if rest != unit || parts.is_empty() {
            parts.push(rest);
        }
        let join = |a, b| Term::Apply(collection.concat, SortId::K, vec![a, b]);
        Ok(parts.into_iter().reduce(join).expect("there is at least one"))
    }

    /// One cell of several, with its key if it is in a map.
    fn item(&mut self, collection: Collection, term: Term, sides: Sides) -> Result<Term> {
        let cell = self.cell(term, sides)?;
        let key = match &cell {
            Term::Apply(_, _, args) if collection.has_keys => args.first().cloned(),
            _ => None,
        };
        let args = key.into_iter().chain([cell]).collect();
        Ok(Term::Apply(collection.item, SortId::K, args))
    }

    /// A cell with everything in it.
    fn cell(&mut self, term: Term, sides: Sides) -> Result<Term> {
        let Term::Cell(id, dots, inside) = term else { unreachable!("only cells come here") };
        let cell = self.cells.cell(id);
        let args = match cell.content {
            Some(sort) => {
                let inside = self.inside(*inside, sides)?;
                vec![self.with_dots(id, sort, dots, inside)?]
            }
            None => {
                let mut mentions = Vec::new();
                collect(*inside, sides, &mut mentions);
                self.children(id, mentions, sides, dots != [false; 2])?
            }
        };
        Ok(Term::Apply(cell.symbol, SortId::K, args))
    }

    /// `X ...` in a cell means `X` and then anything.
    fn with_dots(&mut self, id: CellId, sort: SortId, dots: Sides, inside: Term) -> Result<Term> {
        if dots == [false; 2] {
            return Ok(inside);
        }
        let hook = self.language.hook(sort).to_owned();
        if sort == SortId::K && dots == [false, true] {
            let rest = self.rest(sort);
            return Ok(Term::Sequence(vec![inside, rest]));
        }
        let concat = self.language.collection(sort, "concat");
        let Some(concat) = concat.filter(|_| hook.contains('.')) else {
            let sort = self.language.sort_name(sort);
            return Err(format!("'...' can't stand here in <{}>, a {sort}", self.name(id)));
        };
        let mut term = inside;
        // The order doesn't matter in a map or a set, so there one rest is enough.
        let dots = if hook == "LIST.List" { dots } else { [false, true] };
        if dots[0] {
            let rest = self.rest(sort);
            term = Term::Apply(concat, SortId::K, vec![rest, term]);
        }
        if dots[1] {
            let rest = self.rest(sort);
            term = Term::Apply(concat, SortId::K, vec![term, rest]);
        }
        Ok(term)
    }

    /// Completes every cell in a term.
    fn inside(&mut self, term: Term, sides: Sides) -> Result<Term> {
        if let Term::Cell(..) = term {
            return self.cell(term, sides);
        }
        let mut problem = None;
        let term = term.map(&mut |part| match self.inside(part.clone(), sides) {
            Ok(part) => part,
            Err(message) => {
                problem.get_or_insert(message);
                part
            }
        });
        problem.map_or(Ok(term), Err)
    }

    /// Where a variable for cells stands as an argument, there is a term that holds them.
    fn replace_bags(&self, term: Term) -> Result<Term> {
        let problem = std::cell::RefCell::new(None);
        let term = term.replace(&|name, _| {
            let (parent, covered) = self.bags.get(name)?;
            let cell = self.cells.cell(*parent);
            let Some(fragment) = cell.fragment else {
                problem.replace(Some(format!("'{name}' can't stand for cells here")));
                return None;
            };
            let args = cell.children.iter().map(|&child| {
                if covered.contains(&child) { self.in_bag(name, child) } else { self.none(child) }
            });
            Some(Term::Apply(fragment, SortId::K, args.collect()))
        });
        problem.into_inner().map_or(Ok(term), Err)
    }

    /// What says in such a term that a cell isn't among them.
    fn none(&self, child: CellId) -> Term {
        let cell = self.cells.cell(child);
        let symbol = match (cell.missing, cell.count) {
            (Some(missing), _) => missing,
            (None, Count::Many(Collection { unit, .. })) => unit,
            _ => unreachable!("only a collection has no such symbol"),
        };
        Term::Apply(symbol, SortId::K, Vec::new())
    }
}

/// The variables such as `!X`, once each.
fn fresh_names(mentions: &[Mention]) -> Vec<(Arc<str>, SortId)> {
    let mut names: Vec<(Arc<str>, SortId)> = Vec::new();
    for mention in mentions {
        mention.term.visit(&mut |term| match term {
            Term::Variable(name, sort) if name.starts_with('!') => {
                names.push((name.clone(), *sort));
            }
            _ => {}
        });
    }
    let mut seen = HashSet::new();
    names.retain(|(name, _)| seen.insert(name.clone()));
    names
}

/// The cell whose children are being completed.
struct Context {
    parent: CellId,
    sides: Sides,
    /// The variables that stand for all other cells on each side.
    bags: [Option<Arc<str>>; 2],
    dots: bool,
}
