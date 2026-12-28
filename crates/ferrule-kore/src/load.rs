//! Builds a [`Definition`] from the KORE that K's compiler writes.

use crate::Error;
use crate::attributes::Attributes;
use crate::axioms::{Axiom, Shapes};
use crate::definition::{
    CollectionSymbols, Definition, Origin, Role, Rule, RuleKind, Sort, SortKind, Symbol,
    ValueSorts, is_member,
};
use crate::from_kore::{Converter, Problem};
use crate::syntax::{File, Pattern, PatternId, Sentence, SentenceKind, Sort as WrittenSort};
use ferrule_term::{SortId, Store, SymbolId, TermId, View};
use std::collections::HashMap;
use std::sync::Arc;

/// The priority of a rule that doesn't name one, and of an `owise` rule.
const DEFAULT_PRIORITY: u32 = 50;
const OWISE_PRIORITY: u32 = 200;

impl Definition {
    /// Reads a definition that K compiled to KORE. `file` is only its name, for errors.
    pub fn from_kore(file: &str, text: &str) -> Result<Definition, Error> {
        let syntax = File::parse(file, text)?;
        Loader::new(file, text, &syntax).load()
    }
}

struct Loader<'f, 'a> {
    file: &'f str,
    text: &'a str,
    syntax: &'f File<'a>,
    definition: Definition,
    store: Store,
    /// The sorts that stand for a number of bits, such as `Sort8{}`.
    widths: Vec<(SortId, u32)>,
}

impl<'f, 'a> Loader<'f, 'a> {
    fn new(file: &'f str, text: &'a str, syntax: &'f File<'a>) -> Loader<'f, 'a> {
        let definition = Definition {
            store: Arc::default(),
            sorts: Vec::new(),
            symbols: Vec::new(),
            rules: Vec::new(),
            claims: Vec::new(),
            initializer: None,
            both: SymbolId(0),
            writer: None,
            sort_names: HashMap::new(),
            symbol_names: HashMap::new(),
            values: ValueSorts::default(),
        };
        Loader { file, text, syntax, definition, store: Store::new(), widths: Vec::new() }
    }

    fn load(mut self) -> Result<Definition, Error> {
        for sentence in self.sentences() {
            if let Some((id, message)) = self.attributes(&sentence.attributes).unsupported() {
                return Err(self.error_in(sentence, id, &message));
            }
        }
        self.add_sorts()?;
        self.add_symbols()?;
        self.set_kinds()?;
        self.set_members()?;
        self.add_rules()?;
        self.find_initializer()?;
        self.definition.store = Arc::new(self.store);
        Ok(self.definition)
    }

    fn sentences(&self) -> impl Iterator<Item = &'f Sentence<'a>> + use<'f, 'a> {
        self.syntax.modules.iter().flat_map(|module| &module.sentences)
    }

    fn attributes(&self, list: &'f [PatternId]) -> Attributes<'f, 'a> {
        Attributes { patterns: &self.syntax.patterns, list }
    }

    fn error(&self, offset: usize, message: impl Into<String>) -> Error {
        Error::at(self.file, self.text, offset, message)
    }

    /// An error at a pattern, which also names the place in the source that K compiled.
    fn error_in(&self, sentence: &Sentence, id: PatternId, message: &str) -> Error {
        let offset = self.syntax.patterns.offset(id);
        match self.origin(&sentence.attributes) {
            Some(Origin { file, line }) => {
                self.error(offset, format!("{message} (from {file}:{line})"))
            }
            None => self.error(offset, message),
        }
    }

    /// The place in the source that K compiled, if K has noted one.
    fn origin(&self, attributes: &[PatternId]) -> Option<Origin> {
        let attributes = Attributes { patterns: &self.syntax.patterns, list: attributes };
        let inside = |name, start| {
            attributes.text(name)?.strip_prefix(start)?.strip_suffix(')').map(str::to_owned)
        };
        let file = inside("org'Stop'kframework'Stop'attributes'Stop'Source", "Source(")?;
        let place = inside("org'Stop'kframework'Stop'attributes'Stop'Location", "Location(")?;
        Some(Origin { file, line: place.split(',').next()?.parse().ok()? })
    }

    /// The sorts that are declared with parameters, or the ones without.
    fn sorts(
        &self,
        with_parameters: bool,
    ) -> impl Iterator<Item = (&'f Sentence<'a>, &'a str)> + use<'f, 'a> {
        self.sentences().filter_map(move |sentence| match &sentence.kind {
            SentenceKind::Sort { name, parameters, .. }
                if parameters.is_empty() != with_parameters =>
            {
                Some((sentence, *name))
            }
            _ => None,
        })
    }

    fn add_sorts(&mut self) -> Result<(), Error> {
        for (sentence, name) in self.sorts(false) {
            let sort = self.add_sort(sentence, format!("{name}{{}}"))?;
            let Some(width) = self.attributes(&sentence.attributes).text("nat") else { continue };
            let wrong = |_| self.error(sentence.offset, "the number of bits is out of range");
            let width = width.parse().map_err(wrong)?;
            self.widths.push((sort, width));
        }
        for (sentence, name) in self.sorts(true) {
            if self.attributes(&sentence.attributes).text("hook") != Some("MINT.MInt") {
                return Err(self.error(sentence.offset, "a sort with parameters isn't supported"));
            }
            for (sort, width) in self.widths.clone() {
                let argument = &self.definition.sort(sort).name;
                let sort = self.add_sort(sentence, format!("{name}{{{argument}}}"))?;
                self.definition.sorts[sort.0 as usize].kind = SortKind::Bits(width);
                self.definition.values.bits.insert(width, sort);
            }
        }
        Ok(())
    }

    fn add_sort(&mut self, sentence: &Sentence, name: String) -> Result<SortId, Error> {
        let sort = SortId(number(self.definition.sorts.len()));
        if self.definition.sort_names.insert(name.clone(), sort).is_some() {
            return Err(self.error(sentence.offset, format!("the sort {name} is declared twice")));
        }
        self.definition.sorts.push(Sort { name, kind: SortKind::Plain, members: Vec::new() });
        Ok(sort)
    }

    fn add_symbols(&mut self) -> Result<(), Error> {
        self.definition.both = SymbolId(0);
        self.definition.symbols.push(Symbol {
            name: "\\and{}".to_owned(),
            args: Vec::new(),
            result: SortId(0),
            role: Role::Both,
            hook: None,
            overloads: Vec::new(),
        });
        for sentence in self.sentences() {
            let SentenceKind::Symbol { name, parameters, alias: None, .. } = &sentence.kind else {
                continue;
            };
            // `inj` disappears: see `Converter::injection`.
            if *name == "inj" {
                continue;
            }
            for choice in self.choices(sentence, parameters) {
                self.add_symbol(sentence, &choice)?;
            }
        }
        Ok(())
    }

    /// Every way to fill in the sort parameters of a symbol.
    fn choices(
        &self,
        sentence: &Sentence<'a>,
        parameters: &[&'a str],
    ) -> Vec<Vec<(&'a str, SortId)>> {
        parameters.iter().fold(vec![Vec::new()], |choices, &parameter| {
            let sorts = self.sorts_for(sentence, parameter);
            let extend = |choice: Vec<(&'a str, SortId)>| {
                sorts.iter().map(move |&sort| [&choice[..], &[(parameter, sort)]].concat())
            };
            choices.into_iter().flat_map(extend).collect()
        })
    }

    /// The sorts that a parameter of a symbol can stand for.
    fn sorts_for(&self, sentence: &Sentence, parameter: &str) -> Vec<SortId> {
        let SentenceKind::Symbol { args, result, .. } = &sentence.kind else { return Vec::new() };
        // In `SortMInt{SortWidth}`, a parameter stands for a number of bits.
        let inside =
            |sort: &WrittenSort| sort.args.iter().flatten().any(|sort| sort.name == parameter);
        let is_width = args.iter().chain([result]).any(inside);
        let widths: Vec<SortId> = self.widths.iter().map(|&(sort, _)| sort).collect();
        let all = (0..number(self.definition.sorts.len())).map(SortId);
        all.filter(|sort| widths.contains(sort) == is_width).collect()
    }

    fn add_symbol(
        &mut self,
        sentence: &Sentence<'a>,
        choice: &[(&'a str, SortId)],
    ) -> Result<(), Error> {
        let SentenceKind::Symbol { hooked, name, args, result, .. } = &sentence.kind else {
            unreachable!("the caller has checked it")
        };
        let sorts: Vec<&str> =
            choice.iter().map(|&(_, sort)| &self.definition.sort(sort).name[..]).collect();
        let name = format!("{name}{{{}}}", sorts.join(", "));
        let symbol = SymbolId(number(self.definition.symbols.len()));
        if self.definition.symbol_names.insert(name.clone(), symbol).is_some() {
            return Err(self.error(sentence.offset, format!("{name} is declared twice")));
        }
        let resolve = |sort: &WrittenSort<'a>| {
            self.resolve(sort, choice).map_err(|message| self.error(sentence.offset, message))
        };
        let attributes = Attributes { patterns: &self.syntax.patterns, list: &sentence.attributes };
        let is_function = *hooked || attributes.has("function");
        let symbol = Symbol {
            name,
            args: args.iter().map(resolve).collect::<Result<_, _>>()?,
            result: resolve(result)?,
            role: if is_function { Role::Function } else { Role::Constructor },
            hook: attributes.text("hook").map(str::to_owned),
            overloads: Vec::new(),
        };
        self.definition.symbols.push(symbol);
        Ok(())
    }

    /// The sort that is written like this, where parameters stand for the sorts in `choice`.
    fn resolve(&self, sort: &WrittenSort, choice: &[(&str, SortId)]) -> Result<SortId, String> {
        let Some(args) = &sort.args else {
            let found = choice.iter().find(|(parameter, _)| *parameter == sort.name);
            return found.map(|&(_, sort)| sort).ok_or_else(|| format!("unknown sort {sort}"));
        };
        let names = args.iter().map(|arg| {
            let sort = self.resolve(arg, choice)?;
            Ok(self.definition.sort(sort).name.clone())
        });
        let name =
            format!("{}{{{}}}", sort.name, names.collect::<Result<Vec<_>, String>>()?.join(", "));
        self.definition.find_sort(&name).ok_or_else(|| format!("unknown sort {name}"))
    }

    /// Finds out what the values of each sort are.
    fn set_kinds(&mut self) -> Result<(), Error> {
        for (sentence, name) in self.sorts(false) {
            let attributes = self.attributes(&sentence.attributes);
            let hook = attributes.text("hook").unwrap_or_default();
            let sort =
                self.definition.find_sort(&format!("{name}{{}}")).expect("it was just added");
            let values = &mut self.definition.values;
            let (kind, place) = match hook {
                "BOOL.Bool" => (SortKind::Bool, Some(&mut values.boolean)),
                "INT.Int" => (SortKind::Int, Some(&mut values.int)),
                "BITS.Bits" if values.bits.is_empty() => {
                    (SortKind::AnyBits, Some(&mut values.any_bits))
                }
                "BITS.Bits" => {
                    let message = "a definition can't have both Bits and MInt";
                    return Err(self.error(sentence.offset, message));
                }
                "STRING.String" => (SortKind::String, Some(&mut values.string)),
                "BYTES.Bytes" => (SortKind::Bytes, Some(&mut values.bytes)),
                "LIST.List" => (SortKind::List(self.collection_symbols(sentence, sort, 1)?), None),
                "SET.Set" => (SortKind::Set(self.collection_symbols(sentence, sort, 1)?), None),
                "MAP.Map" => (SortKind::Map(self.collection_symbols(sentence, sort, 2)?), None),
                // Values that aren't known here, such as floats, stay words. Their operations are
                // refused when they are used.
                _ if attributes.has("hasDomainValues") => (SortKind::Words, None),
                _ => (SortKind::Plain, None),
            };
            if let Some(place) = place
                && place.replace(sort).is_some()
            {
                let message = format!("a second sort with the hook {hook} isn't supported");
                return Err(self.error(sentence.offset, message));
            }
            self.definition.sorts[sort.0 as usize].kind = kind;
        }
        Ok(())
    }

    /// The three operations that build a collection. `parts` is how many terms an element has.
    fn collection_symbols(
        &self,
        sentence: &'f Sentence<'a>,
        sort: SortId,
        parts: usize,
    ) -> Result<CollectionSymbols, Error> {
        let attributes = self.attributes(&sentence.attributes);
        let hook = attributes.text("hook").and_then(|hook| hook.split('.').next());
        let find = |name, count: usize| {
            let Some(Pattern::Application { symbol, sorts, .. }) = attributes.application(name)
            else {
                let message = format!("the attribute '{name}' is missing");
                return Err(self.error(sentence.offset, message));
            };
            let found = self.definition.resolve_symbol(symbol, sorts);
            let id = found.map_err(|message| self.error(sentence.offset, message))?;
            let declared = self.definition.symbol(id);
            let wanted = hook.map(|hook| format!("{hook}.{name}"));
            if declared.hook != wanted || declared.args.len() != count || declared.result != sort {
                let message = format!("{symbol} isn't the '{name}' of this sort");
                return Err(self.error(sentence.offset, message));
            }
            Ok(id)
        };
        Ok(CollectionSymbols {
            unit: find("unit", 0)?,
            element: find("element", parts)?,
            concat: find("concat", 2)?,
        })
    }

    /// Each pair of sorts of which K says that the first belongs to the second.
    fn subsorts(&self) -> Result<Vec<(SortId, SortId)>, Error> {
        // It uses a number of bits as a KItem without saying so.
        let item = self.definition.find_sort("SortKItem{}");
        let widths = self.widths.iter().map(|&(sort, _)| sort);
        let mut pairs: Vec<_> = widths.zip(item.into_iter().cycle()).collect();
        for sentence in self.sentences() {
            let Some([small, large]) = self.subsort(sentence) else { continue };
            let resolve = |sort| {
                let found = self.definition.resolve_sort(sort);
                found.map_err(|message| self.error(sentence.offset, message))
            };
            pairs.push((resolve(small)?, resolve(large)?));
        }
        Ok(pairs)
    }

    /// The two sorts, if this says that the first belongs to the second.
    fn subsort(&self, sentence: &Sentence) -> Option<&'f [WrittenSort<'a>; 2]> {
        sentence.attributes.iter().find_map(|&id| match self.syntax.patterns.get(id) {
            Pattern::Application { symbol: "subsort", sorts, .. } => sorts[..].try_into().ok(),
            _ => None,
        })
    }

    /// Finds out which sorts belong to which.
    fn set_members(&mut self) -> Result<(), Error> {
        let count = self.definition.sorts.len();
        let mut members = vec![vec![0u64; count.div_ceil(64)]; count];
        let mut add = |large: usize, small: usize| members[large][small / 64] |= 1 << (small % 64);
        (0..count).for_each(|sort| add(sort, sort));
        for (small, large) in self.subsorts()? {
            add(large.0 as usize, small.0 as usize);
        }
        // Whatever belongs to a member belongs to the whole as well (Warshall's algorithm).
        for middle in 0..count {
            let inner = members[middle].clone();
            let middle = SortId(number(middle));
            for outer in members.iter_mut().filter(|outer| is_member(outer, middle)) {
                outer.iter_mut().zip(&inner).for_each(|(word, more)| *word |= more);
            }
        }
        for (sort, members) in self.definition.sorts.iter_mut().zip(members) {
            sort.members = members;
        }
        Ok(())
    }

    /// Every rule, taken apart.
    fn axioms(&self) -> Result<Vec<(&'f Sentence<'a>, Axiom<'a>)>, Error> {
        let shapes = Shapes { patterns: &self.syntax.patterns };
        let mut axioms = Vec::new();
        for sentence in self.sentences() {
            let SentenceKind::Axiom { claim, pattern, .. } = &sentence.kind else { continue };
            let found = shapes.axiom(*pattern, self.attributes(&sentence.attributes));
            let found = found.map_err(|(id, message)| self.error_in(sentence, id, &message))?;
            let is_step = found.as_ref().is_some_and(|found| found.kind == RuleKind::Rewrite);
            if *claim && !is_step {
                return Err(self.error(sentence.offset, "a claim of this shape isn't supported"));
            }
            axioms.extend(found.map(|axiom| (sentence, axiom)));
        }
        Ok(axioms)
    }

    fn add_rules(&mut self) -> Result<(), Error> {
        let axioms = self.axioms()?;
        // Which constructors have rules must be known before any term is built.
        for (_, axiom) in axioms.iter().filter(|(_, axiom)| axiom.kind == RuleKind::Equation) {
            self.mark_rewritten(axiom.left);
        }
        let breaks: Vec<usize> = self.text.match_indices('\n').map(|(at, _)| at).collect();
        for (sentence, axiom) in &axioms {
            let origin = self.origin(&sentence.attributes).unwrap_or_else(|| Origin {
                file: self.file.to_owned(),
                line: number(breaks.partition_point(|&at| at < sentence.offset)) + 1,
            });
            let rule = self.rule(sentence, axiom, origin);
            let rule = rule.map_err(|(id, message)| self.error_in(sentence, id, &message))?;
            if self.attributes(&sentence.attributes).has("symbol-overload") {
                self.add_overload(&rule);
            }
            let is_claim = matches!(sentence.kind, SentenceKind::Axiom { claim: true, .. });
            let definition = &mut self.definition;
            if is_claim { &mut definition.claims } else { &mut definition.rules }.push(rule);
        }
        Ok(())
    }

    /// The rule turns a symbol into the one that says the same about smaller sorts.
    fn add_overload(&mut self, rule: &Rule) {
        let [left, right] = [rule.left, rule.right].map(|side| self.store.view(side));
        if let (View::App { symbol, .. }, View::App { symbol: smaller, .. }) = (left, right) {
            self.definition.symbols[symbol.0 as usize].overloads.push(smaller);
        }
    }

    fn mark_rewritten(&mut self, left: PatternId) {
        if let Pattern::Application { symbol, sorts, .. } = self.syntax.patterns.get(left)
            && let Ok(symbol) = self.definition.resolve_symbol(symbol, sorts)
        {
            let role = &mut self.definition.symbols[symbol.0 as usize].role;
            if *role == Role::Constructor {
                *role = Role::Rewritten;
            }
        }
    }

    fn rule(
        &mut self,
        sentence: &'f Sentence<'a>,
        axiom: &Axiom<'a>,
        origin: Origin,
    ) -> Result<Rule, Problem> {
        let mut converter = Converter {
            definition: &self.definition,
            store: &mut self.store,
            patterns: &self.syntax.patterns,
            replaced: HashMap::new(),
            is_input: false,
        };
        let mut arguments = HashMap::new();
        for &(variable, pattern) in &axiom.arguments {
            arguments.insert(variable, converter.convert(pattern)?);
        }
        let mut condition = |pattern: Option<PatternId>| match pattern {
            Some(pattern) => converter.convert(pattern).map(|condition| condition.term),
            None => Ok(TermId::TRUE),
        };
        let requires = condition(axiom.requires)?;
        let ensures = condition(axiom.ensures)?;
        let right = converter.convert(axiom.right)?.term;
        converter.replaced = arguments;
        let left = converter.convert(axiom.left)?.term;
        let attributes = Attributes { patterns: &self.syntax.patterns, list: &sentence.attributes };
        Ok(Rule {
            kind: axiom.kind,
            left,
            right,
            requires,
            ensures,
            priority: priority(attributes).map_err(|message| (axiom.left, message))?,
            label: attributes.text("label").map(str::to_owned),
            origin,
            concrete: converter.variables(attributes.find("concrete"))?,
            symbolic: converter.variables(attributes.find("symbolic"))?,
            trusted: attributes.has("trusted"),
        })
    }

    fn find_initializer(&mut self) -> Result<(), Error> {
        let attributes = self.attributes(&self.syntax.attributes);
        if let Some(Pattern::Application { symbol, sorts, .. }) =
            attributes.application("topCellInitializer")
        {
            let symbol = self.definition.resolve_symbol(symbol, sorts);
            self.definition.initializer = Some(symbol.map_err(|message| self.error(0, message))?);
        }
        Ok(())
    }
}

/// Rules with a lower number are tried first.
fn priority(attributes: Attributes) -> Result<u32, String> {
    match attributes.text("priority").or(attributes.text("simplification")) {
        Some(written) => written.parse().map_err(|_| "the priority isn't a number".to_owned()),
        None if attributes.has("owise") => Ok(OWISE_PRIORITY),
        None => Ok(DEFAULT_PRIORITY),
    }
}

fn number(length: usize) -> u32 {
    u32::try_from(length).expect("a definition has fewer than 2^32 parts")
}
