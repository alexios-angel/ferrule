//! The grammar that a module gives to its rules, and the one that it gives to programs.

use crate::language::{
    EVERYWHERE, Kind, Language, Order, Part, Production, ProductionId, SortId, sorts_in,
};
use crate::outer::Sentence;
use crate::scanner::{Scanner, TokenId};
use crate::source::{Problem, number, problem};
use crate::term::CellId;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, PoisonError};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct FormId(pub(crate) u32);

/// One way to write something.
pub(crate) struct Form {
    pub(crate) act: Act,
    pub(crate) yields: Yields,
    pub(crate) steps: Vec<Step>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    Token(TokenId),
    Slot(Slot),
}

/// What a place in a form has room for.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Slot {
    Sort(SortId),
    /// Anything that a rule can say, such as `A => B` or several cells.
    Any,
    /// Cells side by side.
    Cells,
    /// The rest of a list in a program, with at least one element.
    List(usize),
    Rule,
}

/// What a form makes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Yields {
    Sort(SortId),
    /// It fits anywhere, as a variable does. Its sort is worked out later.
    Free,
    /// The sort that its last token names.
    Cast,
    Sequence,
    Cells,
    List(usize),
    Rule,
}

/// What a form means.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Act {
    Apply(ProductionId),
    Token(SortId),
    /// It only groups.
    Group,
    Variable,
    ConfigVariable,
    /// `X:Exp` or `X::Exp`.
    Cast,
    /// `{X}:>Exp`.
    Project,
    Rewrite,
    Sequence,
    EmptySequence,
    /// `X #as Y`.
    Alias,
    /// `<k> ... </k>`, and whether there are dots at each end.
    Cell(CellId, [bool; 2]),
    Join,
    NoCells,
    /// In a program: `a, b, c`, its last element, and nothing.
    ListMore(usize),
    ListLast(usize),
    ListWhole(usize),
    ListEmpty(usize),
    Rule {
        requires: bool,
        ensures: bool,
    },
}

/// The forms with which something can start.
#[derive(Default)]
struct Starts {
    by_token: HashMap<TokenId, Vec<FormId>>,
    /// Those that start with something else than a token.
    always: Vec<FormId>,
}

pub(crate) struct Grammar {
    forms: Vec<Form>,
    pub(crate) scanner: Scanner,
    /// Which sorts belong to which, for this module.
    pub(crate) order: Order,
    /// The same, where an element also counts as a list, which a rule can write for one with a
    /// single element.
    pub(crate) loose: Order,
    /// Every production that can be used.
    pub(crate) productions: BTreeSet<ProductionId>,
    pub(crate) sort_names: Arc<HashMap<String, SortId>>,
    priorities: Arc<Priorities>,
    cell_sorts: BTreeSet<SortId>,
    /// What has been asked for so far.
    starts: Mutex<HashMap<Slot, Starts>>,
}

/// Which production can't stand at an edge of which other.
#[derive(Default)]
struct Priorities {
    language: Vec<(ProductionId, ProductionId)>,
    left: std::collections::HashSet<(ProductionId, ProductionId)>,
    right: std::collections::HashSet<(ProductionId, ProductionId)>,
    edges: HashMap<ProductionId, Vec<usize>>,
}

/// A cell as the grammar needs it.
pub(crate) struct CellShape {
    pub(crate) id: CellId,
    pub(crate) name: String,
    pub(crate) sort: SortId,
    /// The sort of what is in it, unless it holds cells.
    pub(crate) content: Option<SortId>,
}

const VARIABLE: &str = r"[!?]?([A-Z][A-Za-z0-9'_]*|_[A-Z][A-Za-z0-9'_]*|_)";
const CONFIG_VARIABLE: &str = r"\$[A-Z][A-Za-z0-9'_]*";
const CAST: &str = r"::?[A-Z#][A-Za-z0-9#]*(\{[A-Za-z0-9]+\})?";
const PROJECTION: &str = r":>[A-Z#][A-Za-z0-9#]*(\{[A-Za-z0-9]+\})?";

impl Grammar {
    /// The grammar with the productions of these modules, and nothing that only rules can say.
    pub(crate) fn for_programs(
        language: &Language,
        sentences: &[&Sentence],
        visible: &BTreeSet<usize>,
    ) -> Result<Grammar, Problem> {
        let mut grammar = Grammar::empty(language, visible);
        // The forms for lists below make a list of a single element.
        grammar.loose = grammar.order.clone();
        let words = lexical(sentences);
        for index in grammar.productions.clone() {
            if language.production(index).module != EVERYWHERE
                && !language.lists.iter().any(|list| list.cons == index || list.empty == index)
            {
                grammar.add_production(language, &words, index)?;
            }
        }
        for (index, list) in language.lists.iter().enumerate() {
            if !grammar.productions.contains(&list.cons) {
                continue;
            }
            let element = Step::Slot(Slot::Sort(list.element));
            let rest = Step::Slot(Slot::List(index));
            let mut more = vec![element];
            // A list without a separator just has its elements side by side.
            if !list.separator.is_empty() {
                more.push(Step::Token(grammar.scanner.terminal(&list.separator)));
            }
            more.push(rest);
            grammar.add(Act::ListMore(index), Yields::List(index), more);
            grammar.add(Act::ListLast(index), Yields::List(index), vec![element]);
            grammar.add(Act::ListWhole(index), Yields::Sort(list.sort), vec![rest]);
            if !list.nonempty {
                grammar.add(Act::ListEmpty(index), Yields::Sort(list.sort), Vec::new());
            }
        }
        Ok(grammar)
    }

    /// The grammar for the rules of a module: its productions, and what K adds to them.
    pub(crate) fn for_rules(
        language: &Language,
        sentences: &[&Sentence],
        visible: &BTreeSet<usize>,
        cells: &[CellShape],
    ) -> Result<Grammar, Problem> {
        let mut grammar = Grammar::empty(language, visible);
        grammar.cell_sorts = cells.iter().map(|cell| cell.sort).collect();
        let words = lexical(sentences);
        for index in grammar.productions.clone() {
            let production = language.production(index);
            let round = |part: &Part, text: &str| *part == Part::Terminal(text.to_owned());
            // Round brackets can stand around anything here, so the ones of the language would
            // only be a second way to read the same text.
            let is_round = production.parts.len() == 3
                && round(&production.parts[0], "(")
                && round(&production.parts[2], ")");
            if !(production.kind == Kind::Bracket && is_round) {
                grammar.add_production(language, &words, index)?;
            }
        }
        grammar.add_rule_syntax().map_err(|message| (Default::default(), message))?;
        for cell in cells {
            grammar.add_cell(cell);
        }
        Ok(grammar)
    }

    fn empty(language: &Language, visible: &BTreeSet<usize>) -> Grammar {
        let all = language.productions.iter().enumerate();
        let is_visible = |module| visible.contains(&module) || module == EVERYWHERE;
        let productions = all.filter(|(_, production)| is_visible(production.module));
        let productions = productions.map(|(index, _)| ProductionId(number(index))).collect();
        let names = language.sorts.iter().enumerate().filter(|(_, sort)| sort.declared);
        let names = names.map(|(index, sort)| (sort.name.clone(), SortId(number(index))));
        Grammar {
            forms: Vec::new(),
            scanner: Scanner::default(),
            order: order(language, &productions, false),
            loose: order(language, &productions, true),
            productions,
            sort_names: Arc::new(names.collect()),
            priorities: Arc::new(Priorities::new(language)),
            cell_sorts: BTreeSet::new(),
            starts: Mutex::default(),
        }
    }

    fn add(&mut self, act: Act, yields: Yields, steps: Vec<Step>) {
        self.forms.push(Form { act, yields, steps });
    }

    fn add_production(
        &mut self,
        language: &Language,
        words: &HashMap<&str, &str>,
        id: ProductionId,
    ) -> Result<(), Problem> {
        let production = language.production(id);
        let act = match production.kind {
            Kind::Subsort(_) => return Ok(()),
            Kind::Token => Act::Token(production.sort),
            Kind::Bracket => Act::Group,
            Kind::Symbol(_) => Act::Apply(id),
        };
        let mut steps = Vec::new();
        for part in &production.parts {
            steps.push(match part {
                // The separator of a list can be empty.
                Part::Terminal(text) if text.is_empty() => continue,
                Part::Terminal(text) => Step::Token(self.scanner.terminal(text)),
                Part::Sort(sort) => Step::Slot(Slot::Sort(*sort)),
                Part::Regex(regex) => self.regex(production, words, regex)?,
            });
        }
        if act == Act::Token(production.sort) && !matches!(steps[..], [Step::Token(_)]) {
            return problem(production.place, "a token has to be one string or regular expression");
        }
        self.add(act, Yields::Sort(production.sort), steps);
        Ok(())
    }

    fn regex(
        &mut self,
        production: &Production,
        words: &HashMap<&str, &str>,
        regex: &str,
    ) -> Result<Step, Problem> {
        if production.kind != Kind::Token {
            return problem(production.place, "a regular expression needs the attribute 'token'");
        }
        let mut regex = regex.to_owned();
        for (name, meaning) in words {
            regex = regex.replace(&format!("{{{name}}}"), &format!("({meaning})"));
        }
        let precedence = production.attributes.number("prec")?.unwrap_or(0);
        let token = self.scanner.regex(&regex, precedence);
        token.map(Step::Token).map_err(|message| (production.place, message))
    }

    fn add_rule_syntax(&mut self) -> Result<(), String> {
        let [any, sequence, cells, boolean] =
            [Slot::Any, Slot::Sort(SortId::K), Slot::Cells, Slot::Sort(SortId::BOOL)]
                .map(Step::Slot);
        self.add_variables()?;
        let [cast, projection] = [CAST, PROJECTION].map(|regex| self.scanner.regex(regex, 1));
        let (cast, projection) = (Step::Token(cast?), Step::Token(projection?));
        let mut token = |text: &str| Step::Token(self.scanner.terminal(text));
        for (act, yields, steps) in [
            (Act::Group, Yields::Free, vec![token("("), any, token(")")]),
            (Act::Cast, Yields::Cast, vec![any, cast]),
            (Act::Project, Yields::Cast, vec![token("{"), any, token("}"), projection]),
            (Act::Rewrite, Yields::Free, vec![any, token("=>"), any]),
            (Act::Alias, Yields::Free, vec![any, token("#as"), any]),
            (Act::Sequence, Yields::Sequence, vec![sequence, token("~>"), sequence]),
            (Act::EmptySequence, Yields::Sequence, vec![token(".K")]),
            (Act::NoCells, Yields::Cells, vec![token(".Bag")]),
            (Act::Join, Yields::Cells, vec![cells, cells]),
        ] {
            self.add(act, yields, steps);
        }
        self.add_conditions(any, boolean);
        Ok(())
    }

    fn add_variables(&mut self) -> Result<(), String> {
        for (act, regex) in [(Act::Variable, VARIABLE), (Act::ConfigVariable, CONFIG_VARIABLE)] {
            let token = self.scanner.regex(regex, 1)?;
            self.add(act, Yields::Free, vec![Step::Token(token)]);
        }
        Ok(())
    }

    /// A whole rule: its body, then perhaps `requires`, then perhaps `ensures`.
    fn add_conditions(&mut self, body: Step, boolean: Step) {
        for (requires, ensures) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut steps = vec![body];
            for word in [requires.then_some("requires"), ensures.then_some("ensures")] {
                let Some(word) = word else { continue };
                steps.extend([Step::Token(self.scanner.terminal(word)), boolean]);
            }
            self.add(Act::Rule { requires, ensures }, Yields::Rule, steps);
        }
    }

    fn add_cell(&mut self, cell: &CellShape) {
        let mut token = |text: &str| Step::Token(self.scanner.terminal(text));
        let (open, close) =
            (token(&format!("<{}>", cell.name)), token(&format!("</{}>", cell.name)));
        let dots = token("...");
        let inside = Step::Slot(cell.content.map_or(Slot::Cells, Slot::Sort));
        for left in [false, true] {
            for right in [false, true] {
                let mut steps = vec![open];
                steps.extend(left.then_some(dots));
                steps.push(inside);
                steps.extend(right.then_some(dots));
                steps.push(close);
                self.add(Act::Cell(cell.id, [left, right]), Yields::Sort(cell.sort), steps);
            }
        }
    }

    pub(crate) fn form(&self, form: FormId) -> &Form {
        &self.forms[form.0 as usize]
    }

    /// The sort in a cast such as `:Exp` or `:>Exp`.
    pub(crate) fn cast_sort(&self, text: &str) -> Option<SortId> {
        self.sort_names.get(text.trim_start_matches([':', '>'])).copied()
    }

    /// Whether what a form makes fits into a slot.
    pub(crate) fn accepts(&self, slot: Slot, yields: Yields) -> bool {
        match (slot, yields) {
            (Slot::List(wanted), Yields::List(found)) => wanted == found,
            (Slot::Rule, Yields::Rule) => true,
            (Slot::List(_) | Slot::Rule, _) | (_, Yields::List(_) | Yields::Rule) => false,
            (Slot::Any, _) | (_, Yields::Free | Yields::Cast) => true,
            (Slot::Cells, Yields::Sort(sort)) => self.cell_sorts.contains(&sort),
            (Slot::Cells, yields) => yields == Yields::Cells,
            (Slot::Sort(sort), Yields::Sequence) => sort == SortId::K,
            (Slot::Sort(_), Yields::Cells) => false,
            (Slot::Sort(SortId::SAME), Yields::Sort(_)) => true,
            (Slot::Sort(_), Yields::Sort(SortId::SAME)) => true,
            (Slot::Sort(wanted), Yields::Sort(found)) => self.loose.is_below(found, wanted),
        }
    }

    /// Whether there is anything that can fill a slot.
    pub(crate) fn has(&self, slot: Slot) -> bool {
        self.forms.iter().any(|form| self.accepts(slot, form.yields))
    }

    /// The forms that can fill a slot and start with this token.
    pub(crate) fn starts(&self, slot: Slot, next: Option<TokenId>) -> Vec<FormId> {
        let mut known = self.starts.lock().unwrap_or_else(PoisonError::into_inner);
        let starts = known.entry(slot).or_insert_with(|| self.all_starts(slot));
        let by_token = next.and_then(|token| starts.by_token.get(&token));
        starts.always.iter().chain(by_token.into_iter().flatten()).copied().collect()
    }

    fn all_starts(&self, slot: Slot) -> Starts {
        let mut starts = Starts::default();
        let forms = self.forms.iter().enumerate();
        for (index, form) in forms.filter(|(_, form)| self.accepts(slot, form.yields)) {
            let list = match form.steps.first() {
                Some(Step::Token(token)) => starts.by_token.entry(*token).or_default(),
                _ => &mut starts.always,
            };
            list.push(FormId(number(index)));
        }
        starts
    }

    /// Whether the priorities let a production hold another one at this step, which may be at its
    /// left or right edge.
    pub(crate) fn may_stand(
        &self,
        parent: ProductionId,
        child: ProductionId,
        dot: usize,
        edges: [bool; 2],
    ) -> bool {
        self.priorities.allow(parent, child, dot, edges)
    }

    /// Whether the priorities let a form hold another one at this step.
    pub(crate) fn may_hold(&self, parent: FormId, dot: usize, child: FormId) -> bool {
        let (parent, child) = (self.form(parent), self.form(child));
        let is_left = dot == 0;
        let is_right = dot + 1 == parent.steps.len();
        let is_loose = matches!(child.act, Act::Rewrite | Act::Alias | Act::Sequence);
        match (parent.act, child.act) {
            (Act::Apply(parent), Act::Apply(child)) => {
                self.priorities.allow(parent, child, dot, [is_left, is_right])
            }
            (Act::Apply(_), _) => !(is_loose && (is_left || is_right)),
            // A cast belongs to the last thing before it.
            (Act::Cast, _) => !is_loose && !matches!(child.steps.last(), Some(Step::Slot(_))),
            (Act::Sequence, Act::Sequence) => is_left,
            (Act::Sequence, child) => child != Act::Rewrite,
            (Act::Alias, child) => !matches!(child, Act::Rewrite | Act::Sequence | Act::Alias),
            (Act::Rewrite, child) => child != Act::Rewrite,
            (Act::Join, Act::Join) => is_left,
            (Act::Join, _) => !is_loose,
            _ => true,
        }
    }
}

/// Which sorts belong to which, for these productions. `loose` counts the element of a list as a
/// list as well.
fn order(language: &Language, productions: &BTreeSet<ProductionId>, loose: bool) -> Order {
    let subsorts = productions.iter().filter_map(|&id| {
        let production = language.production(id);
        let Kind::Subsort(small) = production.kind else { return None };
        Some((small, production.sort))
    });
    let lists = language.lists.iter().filter(|list| loose && productions.contains(&list.cons));
    let lists = lists.map(|list| (list.element, list.sort));
    Order::new(language.sorts.len(), subsorts.chain(lists))
}

impl Priorities {
    fn new(language: &Language) -> Priorities {
        let mut edges = HashMap::new();
        for (index, production) in language.productions.iter().enumerate() {
            let named = production.attributes.names("applyPriority");
            let named: Vec<usize> = named.filter_map(|text| text.parse().ok()).collect();
            if production.attributes.has("applyPriority") {
                edges.insert(ProductionId(number(index)), positions(&production.parts, &named));
            }
        }
        let mut pairs: Vec<_> = language.priorities.iter().copied().collect();
        pairs.sort_unstable();
        Priorities {
            language: pairs,
            left: language.not_left.clone(),
            right: language.not_right.clone(),
            edges,
        }
    }

    fn allow(
        &self,
        parent: ProductionId,
        child: ProductionId,
        dot: usize,
        [is_left, is_right]: [bool; 2],
    ) -> bool {
        let is_edge = match self.edges.get(&parent) {
            Some(named) => named.contains(&dot),
            None => is_left || is_right,
        };
        let is_loose = is_edge && self.language.binary_search(&(parent, child)).is_ok();
        !(is_loose
            || is_left && self.left.contains(&(parent, child))
            || is_right && self.right.contains(&(parent, child)))
    }
}

/// Which parts the numbers in `applyPriority(1, 3)` mean, as they count only the sorts.
fn positions(parts: &[Part], numbers: &[usize]) -> Vec<usize> {
    let sorts = parts.iter().enumerate().filter(|(_, part)| matches!(part, Part::Sort(_)));
    let places = sorts.enumerate().filter(|(index, _)| numbers.contains(&(index + 1)));
    places.map(|(_, (at, _))| at).collect()
}

/// The names that `syntax lexical` gives to regular expressions.
fn lexical<'s>(sentences: &[&'s Sentence]) -> HashMap<&'s str, &'s str> {
    let words = sentences.iter().filter_map(|sentence| match sentence {
        Sentence::Lexical { name, regex } => Some((&name[..], &regex[..])),
        _ => None,
    });
    words.collect()
}

/// The sorts of the arguments of a production.
pub(crate) fn arguments(language: &Language, production: ProductionId) -> Vec<SortId> {
    sorts_in(&language.production(production).parts)
}
