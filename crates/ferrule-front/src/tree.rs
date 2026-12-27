//! Builds syntax trees out of what the parser found.

use crate::cells::CellId;
use crate::earley::{self, Chart, ItemId};
use crate::grammar::{Act, FormId, Grammar, Slot};
use crate::language::{Kind, Language, ProductionId, SortId};
use crate::scanner::Token;
use crate::source::{Place, Problem, problem};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A piece of a rule or a program, before its sorts are known.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Node {
    pub(crate) place: Place,
    pub(crate) kind: NodeKind,
}

pub(crate) type NodeRef = Arc<Node>;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum NodeKind {
    Apply(ProductionId, Vec<NodeRef>),
    Token(SortId, String),
    Variable(Arc<str>),
    ConfigVariable(Arc<str>),
    Cast(SortId, NodeRef),
    Project(SortId, NodeRef),
    Rewrite(NodeRef, NodeRef),
    Sequence(Vec<NodeRef>),
    Alias(NodeRef, NodeRef),
    Cell(CellId, [bool; 2], NodeRef),
    Cells(Vec<NodeRef>),
    /// The elements of a list in a program, as long as it is being put together.
    Elements(Vec<NodeRef>),
    /// The body of a rule, `requires` and `ensures`.
    Rule(NodeRef, Option<NodeRef>, Option<NodeRef>),
}

/// More ways to read one piece of text than this are not sorted out.
const MOST_WAYS: usize = 512;

/// What is needed to read a text.
pub(crate) struct Reader<'r> {
    pub(crate) language: &'r Language,
    pub(crate) grammar: &'r Grammar,
    /// Pairs of productions where the first is preferred, because its sorts are smaller.
    pub(crate) overloads: &'r HashSet<(ProductionId, ProductionId)>,
}

impl Reader<'_> {
    /// Every way to read a text that the grammar alone can't rule out.
    pub(crate) fn read(
        &self,
        place: Place,
        text: &str,
        wanted: Slot,
        in_program: bool,
    ) -> Result<Vec<NodeRef>, Problem> {
        let tokens =
            self.grammar.scanner.scan(text).map_err(|at| {
                (place.after(at), format!("'{}' isn't known here", word(&text[at..])))
            })?;
        let chart = earley::parse(self.grammar, text, &tokens, wanted)
            .map_err(|stuck| misfit(place, text, tokens.get(stuck)))?;
        let mut builder = Builder {
            reader: self,
            place,
            text,
            tokens: &tokens,
            chart: &chart,
            in_program,
            nodes: HashMap::new(),
            children: HashMap::new(),
        };
        let mut found = Vec::new();
        for &root in &chart.roots {
            found.extend(builder.nodes(root)?.iter().cloned());
        }
        builder.choose(found)
    }
}

type Nodes = Arc<Vec<NodeRef>>;

struct Builder<'b> {
    reader: &'b Reader<'b>,
    place: Place,
    text: &'b str,
    tokens: &'b [Token],
    chart: &'b Chart,
    in_program: bool,
    nodes: HashMap<ItemId, Nodes>,
    children: HashMap<ItemId, Arc<Vec<Vec<NodeRef>>>>,
}

impl Builder<'_> {
    /// Every tree for a finished item.
    fn nodes(&mut self, id: ItemId) -> Result<Nodes, Problem> {
        if let Some(known) = self.nodes.get(&id) {
            return Ok(Arc::clone(known));
        }
        let item = self.chart.item(id);
        let (form, start) = (item.form, item.start);
        // A program can be nested as deeply as its author likes.
        let children = stacker::maybe_grow(256 << 10, 4 << 20, || self.children(id))?;
        let mut nodes = Vec::new();
        for children in children.iter() {
            nodes.push(self.node(form, start, id.end, children)?);
        }
        let nodes = Arc::new(nodes);
        self.nodes.insert(id, Arc::clone(&nodes));
        Ok(nodes)
    }

    /// Every way to fill the slots before the dot of an item.
    fn children(&mut self, id: ItemId) -> Result<Arc<Vec<Vec<NodeRef>>>, Problem> {
        if let Some(known) = self.children.get(&id) {
            return Ok(Arc::clone(known));
        }
        let item = self.chart.item(id);
        let mut all: Vec<Vec<NodeRef>> = Vec::new();
        if item.dot == 0 {
            all.push(Vec::new());
        }
        let mut before: Vec<ItemId> = item.ways.iter().map(|&(previous, _)| previous).collect();
        before.sort_unstable();
        before.dedup();
        for previous in before {
            let choices = self.choices(id, previous)?;
            for prefix in self.children(previous)?.iter() {
                all.extend(longer(prefix, choices.as_deref()));
            }
        }
        if all.len() > MOST_WAYS {
            return problem(self.place_of(item.start), "there are too many ways to read this");
        }
        let all = Arc::new(all);
        self.children.insert(id, Arc::clone(&all));
        Ok(all)
    }

    /// The nodes that can stand between two items, or nothing if a token does.
    fn choices(&mut self, id: ItemId, previous: ItemId) -> Result<Option<Vec<NodeRef>>, Problem> {
        let ways = self.chart.item(id).ways.iter().filter(|(other, _)| *other == previous);
        let nodes: Vec<ItemId> = ways.filter_map(|&(_, node)| node).collect();
        if nodes.is_empty() {
            return Ok(None);
        }
        let mut choices = Vec::new();
        for node in nodes {
            choices.extend(self.nodes(node)?.iter().cloned());
        }
        // What fills the same slot with the same text is one choice.
        self.choose(choices).map(Some)
    }

    fn place_of(&self, token: usize) -> Place {
        self.place.after(self.tokens.get(token).map_or(self.text.len(), |token| token.start))
    }

    fn node(
        &self,
        form: FormId,
        start: usize,
        end: usize,
        children: &[NodeRef],
    ) -> Result<NodeRef, Problem> {
        let place = self.place_of(start);
        let child = |index: usize| Arc::clone(&children[index]);
        let kind = match self.reader.grammar.form(form).act {
            Act::Group => return Ok(child(0)),
            Act::Apply(production) => NodeKind::Apply(production, children.to_vec()),
            Act::Rewrite => NodeKind::Rewrite(child(0), child(1)),
            Act::Alias => NodeKind::Alias(child(0), child(1)),
            Act::EmptySequence => NodeKind::Sequence(Vec::new()),
            Act::NoCells => NodeKind::Cells(Vec::new()),
            Act::Sequence => NodeKind::Sequence(flat(children)),
            Act::Join => NodeKind::Cells(flat(children)),
            Act::Cell(cell, dots) => NodeKind::Cell(cell, dots, child(0)),
            Act::ListEmpty(list) => return Ok(self.list(place, list, &[])),
            Act::ListWhole(list) => return Ok(self.list(place, list, elements(&children[0]))),
            Act::ListLast(_) => NodeKind::Elements(children.to_vec()),
            // They are kept in reverse, so that a long list isn't copied from the front.
            Act::ListMore(_) => {
                NodeKind::Elements([elements(&children[1]), &children[..1]].concat())
            }
            Act::Rule { requires, ensures } => NodeKind::Rule(
                child(0),
                requires.then(|| child(1)),
                ensures.then(|| child(1 + usize::from(requires))),
            ),
            act => self.word(act, start, end, children)?,
        };
        Ok(Arc::new(Node { place, kind }))
    }

    /// What says something with its last token.
    fn word(
        &self,
        act: Act,
        start: usize,
        end: usize,
        children: &[NodeRef],
    ) -> Result<NodeKind, Problem> {
        let token = self.tokens[end - 1];
        let text = &self.text[token.start..token.end];
        let sort = || match self.reader.grammar.cast_sort(text) {
            Some(sort) => Ok(sort),
            None => problem(self.place_of(end - 1), format!("unknown sort in '{text}'")),
        };
        Ok(match act {
            Act::Token(sort) => NodeKind::Token(sort, text.to_owned()),
            // Each `_` is a variable of its own.
            Act::Variable if text == "_" => NodeKind::Variable(format!("_{start}").into()),
            Act::Variable => NodeKind::Variable(text.into()),
            Act::ConfigVariable => NodeKind::ConfigVariable(text.into()),
            Act::Cast => NodeKind::Cast(sort()?, Arc::clone(&children[0])),
            Act::Project => NodeKind::Project(sort()?, Arc::clone(&children[0])),
            _ => unreachable!("`node` has dealt with the others"),
        })
    }

    /// Puts a list together from its elements, the last one first.
    fn list(&self, place: Place, list: usize, elements: &[NodeRef]) -> NodeRef {
        let list = &self.reader.language.lists[list];
        let empty = Arc::new(Node { place, kind: NodeKind::Apply(list.empty, Vec::new()) });
        elements.iter().fold(empty, |rest, element| {
            let kind = NodeKind::Apply(list.cons, vec![Arc::clone(element), rest]);
            Arc::new(Node { place: element.place, kind })
        })
    }

    /// Sorts out several ways to read the same text, as far as that is possible without knowing
    /// the sorts of variables. A program has none, so one way has to be left.
    fn choose(&self, mut nodes: Vec<NodeRef>) -> Result<Vec<NodeRef>, Problem> {
        if nodes.len() < 2 {
            return Ok(nodes);
        }
        let mut distinct: Vec<NodeRef> = Vec::new();
        for node in nodes {
            if !distinct.contains(&node) {
                distinct.push(node);
            }
        }
        nodes = distinct;
        let language = self.reader.language;
        let has = |node: &NodeRef, name| match node.kind {
            NodeKind::Apply(production, _) => language.production(production).attributes.has(name),
            _ => false,
        };
        // In a rule, it matters first which ones fit the sorts, so `typing` does this.
        if self.in_program {
            if nodes.iter().any(|node| has(node, "prefer")) {
                nodes.retain(|node| has(node, "prefer"));
            }
            if nodes.iter().any(|node| !has(node, "avoid")) {
                nodes.retain(|node| !has(node, "avoid"));
            }
        }
        let all = nodes.clone();
        // In a rule, the largest sorts leave the most room for variables. `typing` takes the smallest
        // ones that fit once it knows the sorts of those.
        nodes.retain(|node| {
            !all.iter().any(|other| {
                let (small, large) = if self.in_program { (other, node) } else { (node, other) };
                self.is_overload(small, large)
            })
        });
        if !self.in_program {
            return Ok(nodes);
        }
        match &nodes[..] {
            [_] => Ok(nodes),
            [a, b, ..] => {
                let [a, b] = [a, b].map(|node| describe(language, node));
                problem(nodes[0].place, format!("this can be read as {a} or as {b}"))
            }
            [] => unreachable!("a smallest one is left"),
        }
    }

    fn is_overload(&self, small: &NodeRef, large: &NodeRef) -> bool {
        match (&small.kind, &large.kind) {
            (NodeKind::Apply(small, _), NodeKind::Apply(large, _)) => {
                self.reader.overloads.contains(&(*small, *large))
            }
            _ => false,
        }
    }
}

/// What stands at the start of a text: a whole name, or one other character.
fn word(text: &str) -> &str {
    let is_inside = |c: char| c.is_alphanumeric() || c == '_';
    let name = text.trim_start_matches('#').trim_start_matches(is_inside);
    let first = text.chars().next().map_or(0, char::len_utf8);
    &text[..(text.len() - name.len()).max(first)]
}

/// What to say about the token at which a text stops making sense, or about its end.
fn misfit(place: Place, text: &str, token: Option<&Token>) -> Problem {
    let Some(&Token { start, end, .. }) = token else {
        return (place.after(text.trim_end().len()), "something is missing here".to_owned());
    };
    // This is one thing in K, `[[ ... ]]`.
    let found = if text[start..].starts_with("[[") { "[[" } else { &text[start..end] };
    (place.after(start), format!("'{found}' doesn't fit here"))
}

/// The elements of a list that is being put together, the last one first.
fn elements(node: &Node) -> &[NodeRef] {
    match &node.kind {
        NodeKind::Elements(elements) => elements,
        _ => unreachable!("the grammar puts only elements there"),
    }
}

/// The start of a form with one more child, for each that there can be. A token adds none.
fn longer(prefix: &[NodeRef], choices: Option<&[NodeRef]>) -> Vec<Vec<NodeRef>> {
    let Some(choices) = choices else { return vec![prefix.to_vec()] };
    choices.iter().map(|node| [prefix, std::slice::from_ref(node)].concat()).collect()
}

/// Joins two pieces that may be sequences, or several cells, themselves.
fn flat(children: &[NodeRef]) -> Vec<NodeRef> {
    let parts = children.iter().flat_map(|child| match &child.kind {
        NodeKind::Sequence(items) | NodeKind::Cells(items) => &items[..],
        _ => std::slice::from_ref(child),
    });
    parts.cloned().collect()
}

/// Names what stands at the top of a tree, for errors.
pub(crate) fn describe(language: &Language, node: &Node) -> String {
    match &node.kind {
        NodeKind::Apply(production, _) => match language.production(*production).kind {
            Kind::Symbol(symbol) => format!("'{}'", language.symbol(symbol).name),
            _ => "brackets".to_owned(),
        },
        NodeKind::Token(sort, text) => format!("the {} '{text}'", language.sort_name(*sort)),
        NodeKind::Variable(name) => format!("the variable '{name}'"),
        NodeKind::Rewrite(..) => "a rewrite".to_owned(),
        NodeKind::Sequence(_) => "a sequence".to_owned(),
        NodeKind::Cell(..) | NodeKind::Cells(_) => "cells".to_owned(),
        _ => "something else".to_owned(),
    }
}
