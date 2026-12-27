//! The sorts, productions and symbols that the modules of a definition declare.

use crate::attributes::Attributes;
use crate::modules::Modules;
use crate::outer::{Associativity, Item, Sentence, Syntax, Written};
use crate::source::{Place, Problem, number, problem};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;
use std::hash::Hash;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct SortId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct SymbolId(pub(crate) u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) struct ProductionId(pub(crate) u32);

impl SortId {
    /// Sequences of computations.
    pub(crate) const K: SortId = SortId(0);
    /// One computation. Every other sort belongs to it.
    pub(crate) const ITEM: SortId = SortId(1);
    /// In a symbol such as `#if`, any sort, but the same one everywhere.
    pub(crate) const SAME: SortId = SortId(2);
    pub(crate) const BOOL: SortId = SortId(3);
    pub(crate) const CONFIG_VARIABLE: SortId = SortId(4);
}

const FIRST_SORTS: &[&str] = &["K", "KItem", "{Sort}", "Bool", "KConfigVar"];

/// The module of what every rule can use without importing it, such as `isExp`.
pub(crate) const EVERYWHERE: usize = usize::MAX;

#[derive(Default)]
pub(crate) struct Sort {
    pub(crate) name: String,
    /// Whether a declaration was seen, and not only a use.
    pub(crate) declared: bool,
    pub(crate) attributes: Attributes,
    /// Whether its values are words, such as numbers and names.
    pub(crate) has_tokens: bool,
}

/// An operation as it appears in KORE.
#[derive(Clone)]
pub(crate) struct Symbol {
    /// Its label, such as `_+Int_`.
    pub(crate) name: String,
    pub(crate) args: Vec<SortId>,
    pub(crate) result: SortId,
    pub(crate) role: Role,
    pub(crate) hook: Option<String>,
    /// How it was declared, if it is there once for each width.
    pub(crate) widths: Option<Widths>,
}

/// An operation such as `roundMInt`, which has the width of its argument and the one of its result
/// as parameters.
#[derive(Clone)]
pub(crate) struct Widths {
    /// The label without the widths.
    pub(crate) label: String,
    /// Each parameter, and the width that it has here.
    pub(crate) values: Vec<(String, String)>,
    /// The sorts of the arguments and of the result, as they were written.
    pub(crate) sorts: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Constructor,
    Function,
    Total,
    /// Rules replace it before anything runs.
    Macro,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Terminal(String),
    Regex(String),
    Sort(SortId),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Symbol(SymbolId),
    /// Its text is a value.
    Token,
    /// It only groups, as round brackets do.
    Bracket,
    /// `Exp ::= Int`.
    Subsort(SortId),
}

/// One way to write a term of a sort.
#[derive(Clone)]
pub(crate) struct Production {
    pub(crate) place: Place,
    pub(crate) module: usize,
    pub(crate) sort: SortId,
    pub(crate) parts: Vec<Part>,
    pub(crate) kind: Kind,
    pub(crate) attributes: Attributes,
}

/// `Exps ::= List{Exp, ","}`.
#[derive(Clone)]
pub(crate) struct List {
    pub(crate) sort: SortId,
    pub(crate) element: SortId,
    pub(crate) separator: String,
    pub(crate) nonempty: bool,
    pub(crate) cons: ProductionId,
    pub(crate) empty: ProductionId,
}

/// Everything that the `syntax` sentences say.
#[derive(Default)]
pub(crate) struct Language {
    pub(crate) sorts: Vec<Sort>,
    sort_names: HashMap<String, SortId>,
    pub(crate) symbols: Vec<Symbol>,
    symbol_names: HashMap<String, SymbolId>,
    pub(crate) productions: Vec<Production>,
    pub(crate) lists: Vec<List>,
    /// Pairs where the first binds tighter than the second.
    pub(crate) priorities: HashSet<(ProductionId, ProductionId)>,
    /// Pairs of a parent and what can't be its leftmost child.
    pub(crate) not_left: HashSet<(ProductionId, ProductionId)>,
    /// The same for its rightmost child.
    pub(crate) not_right: HashSet<(ProductionId, ProductionId)>,
}

impl Language {
    pub(crate) fn new(modules: &Modules) -> Result<Language, Problem> {
        let mut language = Language::default();
        for name in FIRST_SORTS {
            let sort = language.sort(name);
            language.sorts[sort.0 as usize].declared = true;
        }
        language.sorts[SortId::BOOL.0 as usize].declared = false;
        language.sorts[SortId::CONFIG_VARIABLE.0 as usize].has_tokens = true;
        language.declare_sorts(modules)?;
        for (index, module) in modules.list.iter().enumerate() {
            for syntax in module.sentences.iter().filter_map(syntax) {
                language.add_syntax(index, &module.name, syntax)?;
            }
        }
        for sentence in modules.list.iter().flat_map(|module| &module.sentences) {
            language.add_order(sentence)?;
        }
        language.close_priorities();
        language.declare_sort("KResult");
        language.add_sort_functions().map_err(|message| (Place::default(), message))?;
        Ok(language)
    }

    /// The sort with this name, which is new if it wasn't there.
    pub(crate) fn sort(&mut self, name: &str) -> SortId {
        if let Some(&sort) = self.sort_names.get(name) {
            return sort;
        }
        let sort = SortId(number(self.sorts.len()));
        self.sort_names.insert(name.to_owned(), sort);
        self.sorts.push(Sort { name: name.to_owned(), ..Sort::default() });
        sort
    }

    pub(crate) fn declare_sort(&mut self, name: &str) -> SortId {
        let sort = self.sort(name);
        self.sorts[sort.0 as usize].declared = true;
        sort
    }

    pub(crate) fn find_sort(&self, name: &str) -> Option<SortId> {
        let sort = self.sort_names.get(name).copied()?;
        self.sorts[sort.0 as usize].declared.then_some(sort)
    }

    pub(crate) fn sort_name(&self, sort: SortId) -> &str {
        &self.sorts[sort.0 as usize].name
    }

    pub(crate) fn hook(&self, sort: SortId) -> &str {
        self.sorts[sort.0 as usize].attributes.text("hook").unwrap_or_default()
    }

    pub(crate) fn symbol(&self, symbol: SymbolId) -> &Symbol {
        &self.symbols[symbol.0 as usize]
    }

    pub(crate) fn production(&self, production: ProductionId) -> &Production {
        &self.productions[production.0 as usize]
    }

    pub(crate) fn find_symbol(&self, name: &str) -> Option<SymbolId> {
        self.symbol_names.get(name).copied()
    }

    /// The function that makes new values of a sort from a number, for variables such as `!X`.
    pub(crate) fn generator(&self, sort: SortId) -> Option<SymbolId> {
        let mut productions = self.productions.iter();
        let is_generator = |p: &&Production| p.sort == sort && p.attributes.has("freshGenerator");
        match productions.find(is_generator)?.kind {
            Kind::Symbol(symbol) => Some(symbol),
            _ => None,
        }
    }

    /// The `unit`, `element` or `concat` of a sort such as `Map`.
    pub(crate) fn collection(&self, sort: SortId, part: &str) -> Option<SymbolId> {
        let name = self.sorts[sort.0 as usize].attributes.text(part)?;
        self.find_symbol(name)
    }

    /// Adds a symbol. One with the same name and sorts is the same symbol.
    pub(crate) fn add_symbol(&mut self, symbol: Symbol) -> Result<SymbolId, String> {
        if let Some(&id) = self.symbol_names.get(&symbol.name) {
            let known = self.symbol(id);
            if known.args == symbol.args && known.result == symbol.result {
                return Ok(id);
            }
            return Err(format!("a second symbol has the name '{}'", symbol.name));
        }
        let id = SymbolId(number(self.symbols.len()));
        self.symbol_names.insert(symbol.name.clone(), id);
        self.symbols.push(symbol);
        Ok(id)
    }

    /// Adds a way to write a term that no module declares.
    pub(crate) fn add_everywhere(&mut self, sort: SortId, parts: Vec<Part>, kind: Kind) {
        let attributes = Attributes::default();
        let place = Place::default();
        self.productions.push(Production {
            place,
            module: EVERYWHERE,
            sort,
            parts,
            kind,
            attributes,
        });
    }

    /// `isExp(X)` for every sort, and the function behind `{X}:>Exp`.
    fn add_sort_functions(&mut self) -> Result<(), String> {
        for index in 0..self.sorts.len() {
            let sort = SortId(number(index));
            if sort == SortId::SAME || !self.sorts[index].declared {
                continue;
            }
            let name = self.sort_name(sort).to_owned();
            let function = |name: String, result, role| Symbol {
                name,
                args: vec![SortId::K],
                result,
                role,
                hook: None,
                widths: None,
            };
            self.add_symbol(function(format!("project:{name}"), sort, Role::Function))?;
            let is_name = format!("is{name}");
            let test = self.add_symbol(function(is_name.clone(), SortId::BOOL, Role::Total))?;
            let terminal = |text: &str| Part::Terminal(text.to_owned());
            let parts =
                vec![terminal(&is_name), terminal("("), Part::Sort(SortId::K), terminal(")")];
            self.add_everywhere(SortId::BOOL, parts, Kind::Symbol(test));
        }
        Ok(())
    }

    fn declare_sorts(&mut self, modules: &Modules) -> Result<(), Problem> {
        let sentences = modules.list.iter().flat_map(|module| &module.sentences);
        // `MInt{Width}` is made for each width, when that is declared.
        let plain = sentences.filter_map(syntax).filter(|syntax| syntax.parameters.is_empty());
        for syntax in plain {
            let sort = self.declare_sort(&syntax.sort);
            let sort = &mut self.sorts[sort.0 as usize];
            sort.has_tokens |= syntax.attributes.has("token");
            if syntax.attributes == Attributes::default() {
                continue;
            }
            if sort.attributes != Attributes::default() {
                return problem(syntax.place, "this sort has attributes already");
            }
            sort.attributes = syntax.attributes.clone();
        }
        Ok(())
    }

    /// Adds the productions of a sentence. One with a width as a parameter is added for each width.
    fn add_syntax(
        &mut self,
        module: usize,
        module_name: &str,
        syntax: &Syntax,
    ) -> Result<(), Problem> {
        let widths = self.widths();
        let same = [self.sort_name(SortId::SAME).to_owned()];
        // Every way to fill in the parameters.
        let mut choices: Vec<Vec<(&str, String)>> = vec![Vec::new()];
        for parameter in &syntax.parameters {
            let values = if *parameter == syntax.sort { &same[..] } else { &widths };
            let longer = choices.iter().flat_map(|choice| {
                let with = |value: &String| [&choice[..], &[(parameter, value.clone())]].concat();
                values.iter().map(with)
            });
            choices = longer.collect();
        }
        for values in choices {
            self.add_blocks(module, module_name, syntax, &values)?;
        }
        Ok(())
    }

    /// The widths of all machine integers that are declared somewhere.
    fn widths(&self) -> Vec<String> {
        let names = self.sorts.iter().filter(|sort| sort.declared).map(|sort| &sort.name);
        let widths = names.filter_map(|name| name.strip_prefix("MInt{")?.strip_suffix('}'));
        widths.map(str::to_owned).collect()
    }

    fn add_blocks(
        &mut self,
        module: usize,
        module_name: &str,
        syntax: &Syntax,
        values: &[(&str, String)],
    ) -> Result<(), Problem> {
        let sort = self.sort(&fill_in(&syntax.sort, values));
        let mut blocks: Vec<Vec<ProductionId>> = Vec::new();
        for block in &syntax.blocks {
            let mut added = Vec::new();
            for written in &block.productions {
                let args = written.items.iter().filter_map(|item| match item {
                    Item::Sort(name) => Some(&name[..]),
                    _ => None,
                });
                let sorts = args.chain([&syntax.sort[..]]).collect();
                let context = Context { module, module_name, sort, sorts, values };
                added.push(self.add_written(&context, written)?);
            }
            if let Some(associativity) = block.associativity {
                self.associate(associativity, &added);
            }
            blocks.push(added);
        }
        self.prioritize(&blocks);
        Ok(())
    }

    /// Each group binds tighter than the ones after it.
    fn prioritize(&mut self, groups: &[Vec<ProductionId>]) {
        for (index, tighter) in groups.iter().enumerate() {
            let looser = groups[index + 1..].iter().flatten();
            let pairs = looser.flat_map(|&loose| tighter.iter().map(move |&tight| (tight, loose)));
            self.priorities.extend(pairs);
        }
    }

    fn add_written(
        &mut self,
        context: &Context,
        written: &Written,
    ) -> Result<ProductionId, Problem> {
        if let [Item::List { element, separator, nonempty }] = &written.items[..] {
            let element = self.sort(&fill_in(element, context.values));
            return self.add_list(context, written, element, separator, *nonempty);
        }
        let mut parts = Vec::new();
        for item in &written.items {
            parts.push(match item {
                Item::Terminal(text) => Part::Terminal(text.clone()),
                // A machine integer such as `5p8` ends with its width.
                Item::Regex(regex) => Part::Regex(
                    context.values.iter().fold(regex.clone(), |regex, (name, value)| {
                        regex.replace(&format!("{{{name}}}"), value)
                    }),
                ),
                Item::Sort(name) => Part::Sort(self.sort(&fill_in(name, context.values))),
                Item::List { .. } => {
                    return problem(written.place, "a list has to stand alone in its production");
                }
            });
        }
        self.add_production(context, written.place, parts, &written.attributes)
    }

    fn add_production(
        &mut self,
        context: &Context,
        place: Place,
        parts: Vec<Part>,
        attributes: &Attributes,
    ) -> Result<ProductionId, Problem> {
        let kind = match &parts[..] {
            _ if attributes.has("token") => {
                self.sorts[context.sort.0 as usize].has_tokens = true;
                Kind::Token
            }
            _ if attributes.has("bracket") => Kind::Bracket,
            [Part::Sort(small)] if !attributes.has("symbol") => Kind::Subsort(*small),
            _ => {
                let label = attributes.text("symbol").filter(|label| !label.is_empty());
                let label = label.map_or_else(|| self.label(context, &parts), str::to_owned);
                let mut symbol = self.symbol_of(label, context.sort, &parts, attributes);
                symbol.widths = self.widths_of(context, &symbol.name);
                for (_, width) in symbol.widths.iter().flat_map(|widths| &widths.values) {
                    let _ = write!(symbol.name, "{{{width}}}");
                }
                let added = self.add_symbol(symbol);
                Kind::Symbol(added.map_err(|message| (place, message))?)
            }
        };
        let id = ProductionId(number(self.productions.len()));
        self.productions.push(Production {
            place,
            module: context.module,
            sort: context.sort,
            parts,
            kind,
            attributes: attributes.clone(),
        });
        for (name, associativity) in [
            ("left", Associativity::Left),
            ("right", Associativity::Right),
            ("non-assoc", Associativity::Not),
        ] {
            if attributes.has(name) {
                self.associate(associativity, &[id]);
            }
        }
        Ok(id)
    }

    fn symbol_of(
        &self,
        name: String,
        result: SortId,
        parts: &[Part],
        attributes: &Attributes,
    ) -> Symbol {
        let role = if attributes.has("macro") || attributes.has("alias") {
            Role::Macro
        } else if attributes.has("total") || attributes.has("functional") {
            Role::Total
        } else if attributes.has("function") {
            Role::Function
        } else {
            Role::Constructor
        };
        let hook = attributes.text("hook").map(str::to_owned);
        Symbol { name, args: sorts_in(parts), result, role, hook, widths: None }
    }

    fn widths_of(&self, context: &Context, label: &str) -> Option<Widths> {
        let same = self.sort_name(SortId::SAME);
        let values = context.values.iter().filter(|(_, value)| value != same);
        let values: Vec<_> =
            values.map(|(name, value)| ((*name).to_owned(), value.clone())).collect();
        let sorts = context.sorts.iter().map(|&sort| sort.to_owned()).collect();
        (!values.is_empty()).then(|| Widths { label: label.to_owned(), values, sorts })
    }

    /// The label that K gives to a production without the attribute `symbol`.
    fn label(&self, context: &Context, parts: &[Part]) -> String {
        let mut label = String::new();
        for part in parts {
            match part {
                Part::Terminal(text) => label.push_str(text),
                _ => label.push('_'),
            }
        }
        label.push('_');
        label.push_str(context.module_name);
        for sort in [context.sort].into_iter().chain(sorts_in(parts)) {
            label.push('_');
            // `MInt{64}` is just `MInt` there.
            let name = self.sort_name(sort).trim_start_matches('{');
            label.push_str(name.split(['{', '}']).next().unwrap_or(name));
        }
        label
    }

    fn add_list(
        &mut self,
        context: &Context,
        written: &Written,
        element: SortId,
        separator: &str,
        nonempty: bool,
    ) -> Result<ProductionId, Problem> {
        let sort = context.sort;
        let parts =
            vec![Part::Sort(element), Part::Terminal(separator.to_owned()), Part::Sort(sort)];
        let label = written.attributes.text("symbol").map(str::to_owned);
        let label = label.unwrap_or_else(|| self.label(context, &parts));
        let cons = self.add_production(context, written.place, parts, &written.attributes)?;
        let name = self.sort_name(sort).to_owned();
        let mut attributes = Attributes::default();
        attributes.add(written.place, "symbol", &format!(".List{{\"{label}\"}}_{name}"));
        if let Some(group) = written.attributes.text("overload") {
            attributes.add(written.place, "overload", &format!("{group} empty"));
        }
        let parts = vec![Part::Terminal(format!(".{name}"))];
        let empty = self.add_production(context, written.place, parts, &attributes)?;
        let separator = separator.to_owned();
        self.lists.push(List { sort, element, separator, nonempty, cons, empty });
        Ok(cons)
    }

    /// Of these productions, none can stand on the side where it would be read the wrong way.
    fn associate(&mut self, associativity: Associativity, group: &[ProductionId]) {
        let pairs = || group.iter().flat_map(|&a| group.iter().map(move |&b| (a, b)));
        if associativity != Associativity::Left {
            self.not_left.extend(pairs());
        }
        if associativity != Associativity::Right {
            self.not_right.extend(pairs());
        }
    }

    /// `syntax priority` and `syntax left` name symbols or groups.
    fn add_order(&mut self, sentence: &Sentence) -> Result<(), Problem> {
        match sentence {
            Sentence::Priority(place, groups) => {
                let groups = groups.iter().map(|names| self.group(*place, names));
                let groups = groups.collect::<Result<Vec<_>, _>>()?;
                self.prioritize(&groups);
            }
            Sentence::Associativity(place, associativity, names) => {
                let group = self.group(*place, names)?;
                self.associate(*associativity, &group);
            }
            _ => {}
        }
        Ok(())
    }

    fn group(&self, place: Place, names: &[String]) -> Result<Vec<ProductionId>, Problem> {
        let mut found = Vec::new();
        for name in names {
            let before = found.len();
            let productions = self.productions.iter().enumerate();
            let named = productions.filter(|(_, production)| self.is_called(production, name));
            found.extend(named.map(|(index, _)| ProductionId(number(index))));
            if found.len() == before {
                return problem(place, format!("no production has the name or group '{name}'"));
            }
        }
        Ok(found)
    }

    fn is_called(&self, production: &Production, name: &str) -> bool {
        let label = match production.kind {
            Kind::Symbol(symbol) => {
                let symbol = self.symbol(symbol);
                Some(symbol.widths.as_ref().map_or(&symbol.name, |widths| &widths.label))
            }
            _ => None,
        };
        label.is_some_and(|label| label == name)
            || production.attributes.names("group").any(|group| group == name)
    }

    /// If `a` binds tighter than `b`, and `b` tighter than `c`, then `a` binds tighter than `c`.
    fn close_priorities(&mut self) {
        let mut looser: HashMap<ProductionId, Vec<ProductionId>> = HashMap::new();
        for &(tight, loose) in &self.priorities {
            looser.entry(tight).or_default().push(loose);
        }
        let next = |id: ProductionId| looser.get(&id).into_iter().flatten().copied();
        for (&tight, loose) in &looser {
            let all = loose.iter().flat_map(|&id| reachable(id, next));
            self.priorities.extend(all.map(|loose| (tight, loose)));
        }
    }

    /// The first sort that is used and never declared.
    pub(crate) fn undeclared(&self) -> Option<Problem> {
        self.productions.iter().find_map(|production| {
            let sorts = sorts_in(&production.parts);
            let sort = sorts.iter().find(|sort| !self.sorts[sort.0 as usize].declared)?;
            Some((production.place, format!("unknown sort '{}'", self.sort_name(*sort))))
        })
    }

    /// Each pair of productions with the same `overload` where the first is about smaller sorts.
    pub(crate) fn overloads(&self, order: &Order) -> Vec<(ProductionId, ProductionId)> {
        let all = self.productions.iter().enumerate();
        let mut groups: BTreeMap<&str, Vec<(ProductionId, &Production)>> = BTreeMap::new();
        for (index, production) in all {
            if let Some(group) = production.attributes.text("overload") {
                groups.entry(group).or_default().push((ProductionId(number(index)), production));
            }
        }
        let pairs = groups.values().flat_map(|group| {
            group.iter().flat_map(move |&small| group.iter().map(move |&large| (small, large)))
        });
        let is_smaller = |((a, small), (b, large)): &((_, &Production), (_, &Production))| {
            let (args, others) = (sorts_in(&small.parts), sorts_in(&large.parts));
            a != b
                && order.is_below(small.sort, large.sort)
                && args.len() == others.len()
                && args.iter().zip(&others).all(|(&a, &b)| order.is_below(a, b))
        };
        pairs.filter(is_smaller).map(|((small, _), (large, _))| (small, large)).collect()
    }
}

fn syntax(sentence: &Sentence) -> Option<&Syntax> {
    match sentence {
        Sentence::Syntax(syntax) => Some(syntax),
        _ => None,
    }
}

/// Everything that can be reached from a start, itself included.
pub(crate) fn reachable<T: Copy + Eq + Hash, I: IntoIterator<Item = T>>(
    start: T,
    next: impl Fn(T) -> I,
) -> HashSet<T> {
    let mut found = HashSet::new();
    let mut open = vec![start];
    while let Some(here) = open.pop() {
        if found.insert(here) {
            open.extend(next(here));
        }
    }
    found
}

struct Context<'c> {
    module: usize,
    module_name: &'c str,
    sort: SortId,
    /// The sorts of the arguments and of the result, as they were written.
    sorts: Vec<&'c str>,
    /// What the parameters of the sentence stand for this time.
    values: &'c [(&'c str, String)],
}

/// The sort with this name, where parameters are replaced by what they stand for.
fn fill_in(name: &str, values: &[(&str, String)]) -> String {
    values.iter().fold(name.to_owned(), |name, (parameter, value)| {
        if name == *parameter {
            return value.clone();
        }
        name.replace(&format!("{{{parameter}}}"), &format!("{{{value}}}"))
    })
}

pub(crate) fn sorts_in(parts: &[Part]) -> Vec<SortId> {
    let sorts = parts.iter().filter_map(|part| match part {
        Part::Sort(sort) => Some(*sort),
        _ => None,
    });
    sorts.collect()
}

/// Which sorts belong to which.
#[derive(Clone, Default)]
pub(crate) struct Order {
    /// For each sort, the ones below it, itself included.
    below: Arc<Vec<HashSet<SortId>>>,
}

impl Order {
    pub(crate) fn new(count: usize, pairs: impl IntoIterator<Item = (SortId, SortId)>) -> Order {
        let mut direct = vec![Vec::new(); count];
        for (small, large) in pairs {
            direct[large.0 as usize].push(small);
        }
        let next = |sort: SortId| direct[sort.0 as usize].iter().copied();
        let below = (0..count).map(|sort| reachable(SortId(number(sort)), next));
        let mut below: Vec<HashSet<SortId>> = below.collect();
        // Every sort belongs to these two.
        let all: HashSet<SortId> = (0..count).map(|sort| SortId(number(sort))).collect();
        below[SortId::ITEM.0 as usize] = &all - &HashSet::from([SortId::K]);
        below[SortId::K.0 as usize] = all;
        Order { below: Arc::new(below) }
    }

    /// Whether every term of the first sort is one of the second.
    pub(crate) fn is_below(&self, small: SortId, large: SortId) -> bool {
        self.below[large.0 as usize].contains(&small)
    }

    pub(crate) fn below(&self, sort: SortId) -> &HashSet<SortId> {
        &self.below[sort.0 as usize]
    }
}
