//! Writes everything as KORE, the language that the engine loads.

use crate::cells::Cells;
use crate::language::{Kind, Language, Order, Role, SortId, SymbolId, Widths};
use crate::rule::{Rule, RuleKind};
use crate::source::{Place, Sources};
use crate::term::{Side, Term};
use ferrule_kore::{encode, quote, unquote};
use std::collections::BTreeSet;
use std::fmt::Write;

pub(crate) struct Emitter<'e> {
    pub(crate) language: &'e Language,
    pub(crate) order: &'e Order,
}

type Result<T> = std::result::Result<T, String>;

impl Emitter<'_> {
    pub(crate) fn sort(&self, sort: SortId) -> String {
        let name = self.language.sort_name(sort);
        if sort == SortId::SAME { "SortSort".to_owned() } else { Self::sort_named(name) }
    }

    fn sort_named(name: &str) -> String {
        match name.split_once('{') {
            Some((name, width)) => {
                format!("Sort{name}{{{}}}", Self::width(width.trim_end_matches('}')))
            }
            None => format!("Sort{}{{}}", encode(name)),
        }
    }

    fn is_generic(&self, symbol: SymbolId) -> bool {
        self.language.symbol(symbol).result == SortId::SAME
    }

    /// A sort such as `MInt{64}`, or `MInt{Width}` in a declaration.
    fn width(width: &str) -> String {
        let is_number = width.starts_with(|first: char| first.is_ascii_digit());
        format!("Sort{width}{}", if is_number { "{}" } else { "" })
    }

    fn symbol(&self, symbol: SymbolId, same: SortId) -> String {
        if let Some(Widths { label, values, .. }) = &self.language.symbol(symbol).widths {
            let widths: Vec<String> = values.iter().map(|(_, value)| Self::width(value)).collect();
            return format!("Lbl{}{{{}}}", encode(label), widths.join(","));
        }
        let name = encode(&self.language.symbol(symbol).name);
        let parameter = if self.is_generic(symbol) { self.sort(same) } else { String::new() };
        format!("Lbl{name}{{{parameter}}}")
    }

    /// A term, with what it takes to stand where the other sort is wanted.
    pub(crate) fn term(&self, term: &Term, expected: SortId) -> Result<String> {
        stacker::maybe_grow(64 << 10, 4 << 20, || self.term_inside(term, expected))
    }

    fn term_inside(&self, term: &Term, expected: SortId) -> Result<String> {
        let sort = term.sort(self.language);
        if sort == expected && !matches!(term, Term::Sequence(_)) {
            return self.plain(term);
        }
        match (term, expected) {
            (Term::Sequence(items), SortId::K) => self.sequence(items),
            (Term::Sequence(items), _) if items.len() == 1 => self.term(&items[0], expected),
            (_, SortId::K) => {
                Ok(format!("kseq{{}}({},dotk{{}}())", self.term(term, SortId::ITEM)?))
            }
            _ if self.order.is_below(sort, expected) => {
                let [small, large] = [sort, expected].map(|sort| self.sort(sort));
                Ok(format!("inj{{{small},{large}}}({})", self.plain(term)?))
            }
            _ => {
                let [found, wanted] = [sort, expected].map(|sort| self.language.sort_name(sort));
                Err(format!("a {found} stands where a {wanted} is needed"))
            }
        }
    }

    fn sequence(&self, items: &[Term]) -> Result<String> {
        let Some((last, before)) = items.split_last() else { return Ok("dotk{}()".to_owned()) };
        before.iter().rev().try_fold(self.term(last, SortId::K)?, |rest, item| {
            Ok(if item.sort(self.language) == SortId::K {
                format!("append{{}}({},{rest})", self.term(item, SortId::K)?)
            } else {
                format!("kseq{{}}({},{rest})", self.term(item, SortId::ITEM)?)
            })
        })
    }

    fn plain(&self, term: &Term) -> Result<String> {
        match term {
            Term::Apply(symbol, same, args) => {
                let sorts = &self.language.symbol(*symbol).args;
                let args = args.iter().zip(sorts).map(|(arg, &sort)| {
                    self.term(arg, if sort == SortId::SAME { *same } else { sort })
                });
                let args = args.collect::<Result<Vec<_>>>()?.join(",");
                Ok(format!("{}({args})", self.symbol(*symbol, *same)))
            }
            Term::Token(sort, text) => {
                let value = self.value(*sort, text)?;
                Ok(format!("\\dv{{{}}}({})", self.sort(*sort), quote(&value)))
            }
            Term::Variable(name, sort) => Ok(self.variable(name, *sort)),
            Term::Alias(term, name, sort) => Ok(format!(
                "\\and{{{}}}({},{})",
                self.sort(*sort),
                self.term(term, *sort)?,
                self.variable(name, *sort)
            )),
            Term::Sequence(items) => self.sequence(items),
            Term::Cell(..) | Term::Cells(_) => Err("cells can't stand here".to_owned()),
            Term::Rewrite(..) => Err("'=>' can't stand here".to_owned()),
        }
    }

    /// The value that a token stands for. It is written in the way of the language, with quotes
    /// around a string for example.
    fn value(&self, sort: SortId, text: &str) -> Result<String> {
        let unquote = |text| match unquote(text) {
            Ok(text) => Ok(text.into_owned()),
            Err((_, message)) => Err(message.to_owned()),
        };
        match self.language.hook(sort) {
            "STRING.String" => unquote(text),
            "BYTES.Bytes" => unquote(&text[1..]),
            "INT.Int" => Ok(text.trim_start_matches('+').to_owned()),
            _ => Ok(text.to_owned()),
        }
    }

    fn variable(&self, name: &str, sort: SortId) -> String {
        format!("Var{}:{}", encode(name), self.sort(sort))
    }

    fn condition(&self, sort: &str, condition: Option<&Term>) -> Result<String> {
        let Some(condition) = condition else { return Ok(format!("\\top{{{sort}}}()")) };
        let boolean = self.sort(SortId::BOOL);
        let condition = self.term(condition, SortId::BOOL)?;
        let is_true = format!("\\dv{{{boolean}}}(\"true\")");
        Ok(format!("\\equals{{{boolean},{sort}}}({condition},{is_true})"))
    }

    fn rule(&self, rule: &Rule, sources: &Sources) -> Result<String> {
        let [left, right] = [Side::Left, Side::Right].map(|side| rule.body.clone().side(side));
        let mut text = match (rule.kind, &left) {
            (RuleKind::Equation, Term::Apply(symbol, same, args)) => {
                self.equation(rule, (*symbol, *same), args, &right)?
            }
            (RuleKind::Simplification, _) => self.simplification(rule, &left, &right)?,
            _ => self.step(rule, &left, &right)?,
        };
        text.push_str(&self.attributes(rule, sources));
        Ok(text)
    }

    fn step(&self, rule: &Rule, left: &Term, right: &Term) -> Result<String> {
        let top = left.sort(self.language);
        let sort = self.sort(top);
        let left = self.term(left, top)?;
        let right = self.term(right, top)?;
        let requires = self.condition(&sort, rule.requires.as_ref())?;
        let ensures = self.condition(&sort, rule.ensures.as_ref())?;
        let what = if rule.kind == RuleKind::Claim { "claim" } else { "axiom" };
        Ok(format!(
            "{what}{{}} \\rewrites{{{sort}}}(\\and{{{sort}}}({left},{requires}),\\and{{{sort}}}({right},{ensures}))"
        ))
    }

    /// Its left side can have calls inside, so the patterns stay in their places.
    fn simplification(&self, rule: &Rule, left: &Term, right: &Term) -> Result<String> {
        let top = left.sort(self.language);
        let sort = self.sort(top);
        let (left, right) = (self.term(left, top)?, self.term(right, top)?);
        let requires = self.condition("R", rule.requires.as_ref())?;
        Ok(format!(
            "axiom{{R}} \\implies{{R}}({requires},\\equals{{{sort},R}}({left},\\and{{{sort}}}({right},\\top{{{sort}}}())))"
        ))
    }

    /// What a function gives. A variable stands for each argument, and the pattern beside it.
    fn equation(
        &self,
        rule: &Rule,
        (symbol, same): (SymbolId, SortId),
        args: &[Term],
        right: &Term,
    ) -> Result<String> {
        let (names, wanted) = self.arguments(symbol, same, args)?;
        let left = format!("{}({names})", self.symbol(symbol, same));
        let result = concrete(self.language.symbol(symbol).result, same);
        let right = self.term(right, result)?;
        let sort = self.sort(result);
        let requires = self.condition("R", rule.requires.as_ref())?;
        let ensures = self.condition(&sort, rule.ensures.as_ref())?;
        Ok(format!(
            "axiom{{R}} \\implies{{R}}(\\and{{R}}({requires},{wanted}),\\equals{{{sort},R}}({left},\\and{{{sort}}}({right},{ensures})))"
        ))
    }

    /// The variables for the arguments of a function, and the condition that each fits its pattern.
    fn arguments(&self, symbol: SymbolId, same: SortId, args: &[Term]) -> Result<(String, String)> {
        let sorts = &self.language.symbol(symbol).args;
        let mut wanted = String::from("\\top{R}()");
        let mut names = Vec::new();
        for (index, (arg, &sort)) in args.iter().zip(sorts).enumerate().rev() {
            let pattern = self.term(arg, concrete(sort, same))?;
            let sort = self.sort(concrete(sort, same));
            let name = format!("X{index}:{sort}");
            wanted = format!("\\and{{R}}(\\in{{{sort},R}}({name},{pattern}),{wanted})");
            names.insert(0, name);
        }
        Ok((names.join(","), wanted))
    }

    fn attributes(&self, rule: &Rule, sources: &Sources) -> String {
        let mut list = Vec::new();
        if rule.owise {
            list.push("owise{}()".to_owned());
        }
        if let Some(priority) = rule.priority {
            list.push(format!("priority{{}}(\"{priority}\")"));
        }
        if let Some(label) = &rule.label {
            list.push(format!("label{{}}({})", quote(label)));
        }
        let left = rule.body.clone().side(Side::Left);
        if let (RuleKind::Equation, Term::Apply(symbol, _, _)) = (rule.kind, &left)
            && self.language.symbol(*symbol).role == Role::Constructor
        {
            list.push("anywhere{}()".to_owned());
        }
        if rule.kind == RuleKind::Claim && rule.attributes.has("trusted") {
            list.push("trusted{}()".to_owned());
        }
        if rule.kind == RuleKind::Simplification {
            self.simplification_attributes(rule, &left, &mut list);
        }
        let (name, line, column) = sources.locate(rule.place);
        let start = "org'Stop'kframework'Stop'attributes'Stop'";
        list.push(format!("{start}Location{{}}(\"Location({line},{column},{line},{column})\")"));
        list.push(format!("{start}Source{{}}({})", quote(&format!("Source({name})"))));
        format!(" [{}]", list.join(","))
    }

    fn simplification_attributes(&self, rule: &Rule, left: &Term, list: &mut Vec<String>) {
        let order = match rule.attributes.text("simplification") {
            Some(number) if !number.is_empty() => quote(number),
            _ => String::new(),
        };
        list.push(format!("simplification{{}}({order})"));
        if rule.attributes.has("trusted") {
            list.push("trusted{}()".to_owned());
        }
        for name in ["concrete", "symbolic"].into_iter().filter(|name| rule.attributes.has(name)) {
            let wanted: Vec<&str> = rule.attributes.names(name).collect();
            let mut variables = BTreeSet::new();
            left.visit(&mut |term| match term {
                Term::Variable(own, sort) if wanted.contains(&&**own) => {
                    variables.insert(self.variable(own, *sort));
                }
                _ => {}
            });
            let variables: Vec<String> = variables.into_iter().collect();
            list.push(format!("{name}{{}}({})", variables.join(",")));
        }
    }

    fn declare_sorts(&self, text: &mut String) {
        let mut widths = false;
        for (index, sort) in self.language.sorts.iter().enumerate() {
            let id = SortId(crate::source::number(index));
            if !sort.declared || id == SortId::SAME {
                continue;
            }
            if let Some(width) = sort.name.strip_prefix("MInt{") {
                let width = width.trim_end_matches('}');
                let _ = writeln!(text, "sort Sort{width}{{}} [nat{{}}(\"{width}\")]");
                widths = true;
            } else {
                self.declare_sort(text, id, sort.has_tokens);
            }
        }
        if widths {
            text.push_str(
                "hooked-sort SortMInt{SortWidth} [hook{}(\"MINT.MInt\"),hasDomainValues{}()]\n",
            );
        }
    }

    fn declare_sort(&self, text: &mut String, id: SortId, has_tokens: bool) {
        let mut list = Vec::new();
        let hook = self.language.hook(id);
        if !hook.is_empty() {
            list.push(format!("hook{{}}(\"{hook}\")"));
        }
        let parts = ["unit", "element", "concat"].into_iter();
        let symbols = parts.filter_map(|part| Some((part, self.language.collection(id, part)?)));
        list.extend(
            symbols.map(|(part, symbol)| format!("{part}{{}}({}())", self.symbol(symbol, id))),
        );
        if has_tokens {
            list.push("hasDomainValues{}()".to_owned());
        }
        let hooked = if hook.is_empty() { "" } else { "hooked-" };
        let _ = writeln!(text, "{hooked}sort {} [{}]", self.sort(id), list.join(","));
    }

    fn declare_symbol(&self, id: SymbolId) -> String {
        let symbol = self.language.symbol(id);
        let mut list = Vec::new();
        match symbol.role {
            Role::Constructor | Role::Macro => list.push("constructor{}()".to_owned()),
            Role::Function => list.push("function{}()".to_owned()),
            Role::Total => list.extend(["function{}()", "total{}()"].map(str::to_owned)),
        }
        list.extend(symbol.hook.iter().map(|hook| format!("hook{{}}(\"{hook}\")")));
        let hooked = if symbol.hook.is_some() { "hooked-" } else { "" };
        let (name, sorts) = self.signature(id);
        let (result, args) = sorts.split_last().expect("the result comes last");
        format!("{hooked}symbol Lbl{name}({}) : {result} [{}]\n", args.join(","), list.join(","))
    }

    /// The name of a symbol with its parameters, and the sorts of its arguments and its result.
    fn signature(&self, id: SymbolId) -> (String, Vec<String>) {
        let symbol = self.language.symbol(id);
        if let Some(Widths { label, values, sorts }) = &symbol.widths {
            let names: Vec<String> = values.iter().map(|(name, _)| Self::width(name)).collect();
            let sorts = sorts.iter().map(|sort| Self::sort_named(sort)).collect();
            return (format!("{}{{{}}}", encode(label), names.join(",")), sorts);
        }
        let parameter = if self.is_generic(id) { "SortSort" } else { "" };
        let sorts = symbol.args.iter().chain([&symbol.result]).map(|&sort| self.sort(sort));
        (format!("{}{{{parameter}}}", encode(&symbol.name)), sorts.collect())
    }

    fn facts(&self, text: &mut String) {
        for (index, sort) in self.language.sorts.iter().enumerate() {
            let id = SortId(crate::source::number(index));
            if sort.declared && ![SortId::K, SortId::ITEM, SortId::SAME].contains(&id) {
                self.subsort(text, id, SortId::ITEM);
            }
        }
        for production in &self.language.productions {
            if let Kind::Subsort(small) = production.kind {
                self.subsort(text, small, production.sort);
            }
        }
        for (small, large) in self.language.overloads(self.order) {
            let symbols = [small, large].map(|id| self.language.production(id).kind);
            let [Kind::Symbol(small), Kind::Symbol(large)] = symbols else { continue };
            let _ = self.overload(text, small, large);
        }
    }

    fn subsort(&self, text: &mut String, small: SortId, large: SortId) {
        let [small, large] = [small, large].map(|sort| self.sort(sort));
        let _ = writeln!(
            text,
            "axiom{{R}} \\exists{{R}}(Val:{large},\\equals{{{large},R}}(Val:{large},inj{{{small},{large}}}(From:{small}))) [subsort{{{small},{large}}}()]"
        );
    }

    /// The term with the large sorts is the one with the small ones, where both are possible.
    fn overload(&self, text: &mut String, small: SymbolId, large: SymbolId) -> Result<()> {
        let args = self.language.symbol(small).args.iter().enumerate();
        let args: Vec<Term> =
            args.map(|(index, &sort)| Term::Variable(format!("K{index}").into(), sort)).collect();
        let sort = self.language.symbol(large).result;
        let left = self.term(&Term::Apply(large, SortId::K, args.clone()), sort)?;
        let right = self.term(&Term::Apply(small, SortId::K, args), sort)?;
        let [small, large] = [small, large].map(|symbol| self.symbol(symbol, SortId::K));
        let sort = self.sort(sort);
        let _ = writeln!(
            text,
            "axiom{{R}} \\equals{{{sort},R}}({left},{right}) [symbol-overload{{}}({large}(),{small}())]"
        );
        Ok(())
    }

    /// The whole definition.
    pub(crate) fn definition(
        &self,
        cells: &Cells,
        rules: &[Rule],
        sources: &Sources,
    ) -> std::result::Result<String, (Place, String)> {
        let init = self.symbol(cells.cell(Cells::TOP).init, SortId::K);
        let mut text = format!("[topCellInitializer{{}}({init}())]\nmodule DEFINITION\n");
        self.declare_sorts(&mut text);
        text.push_str(
            "symbol kseq{}(SortKItem{},SortK{}) : SortK{} [constructor{}()]\n\
             symbol dotk{}() : SortK{} [constructor{}()]\n\
             symbol append{}(SortK{},SortK{}) : SortK{} [function{}()]\n\
             symbol inj{From,To}(From) : To [sortInjection{}()]\n\
             axiom{R} \\implies{R}(\\and{R}(\\top{R}(),\\and{R}(\\in{SortK{},R}(X0:SortK{},dotk{}()),\\and{R}(\\in{SortK{},R}(X1:SortK{},TAIL:SortK{}),\\top{R}()))),\\equals{SortK{},R}(append{}(X0:SortK{},X1:SortK{}),\\and{SortK{}}(TAIL:SortK{},\\top{SortK{}}()))) []\n\
             axiom{R} \\implies{R}(\\and{R}(\\top{R}(),\\and{R}(\\in{SortK{},R}(X0:SortK{},kseq{}(K:SortKItem{},KS:SortK{})),\\and{R}(\\in{SortK{},R}(X1:SortK{},TAIL:SortK{}),\\top{R}()))),\\equals{SortK{},R}(append{}(X0:SortK{},X1:SortK{}),\\and{SortK{}}(kseq{}(K:SortKItem{},append{}(KS:SortK{},TAIL:SortK{})),\\top{SortK{}}()))) []\n",
        );
        let used = Emitter::used(rules);
        let mut labels = BTreeSet::new();
        for index in 0..self.language.symbols.len() {
            let id = SymbolId(crate::source::number(index));
            let symbol = self.language.symbol(id);
            // The functions for every sort would be most of the text, and few are used.
            let is_generated = symbol.name.starts_with("project:")
                || symbol.name.strip_prefix("is").is_some_and(|sort| {
                    symbol.result == SortId::BOOL && self.language.find_sort(sort).is_some()
                });
            // One declaration is for all widths.
            let is_first = symbol.widths.as_ref().is_none_or(|widths| labels.insert(&widths.label));
            if is_first && (!is_generated || used.contains(&id)) {
                text.push_str(&self.declare_symbol(id));
            }
        }
        self.facts(&mut text);
        for rule in rules {
            let rule = self.rule(rule, sources).map_err(|message| (rule.place, message))?;
            text.push_str(&rule);
            text.push('\n');
        }
        text.push_str("endmodule []\n");
        Ok(text)
    }

    /// The symbols that a rule mentions.
    pub(crate) fn used(rules: &[Rule]) -> BTreeSet<SymbolId> {
        let mut used = BTreeSet::new();
        let mut see = |term: &Term| {
            if let Term::Apply(symbol, _, _) = term {
                used.insert(*symbol);
            }
        };
        for rule in rules {
            for term in [Some(&rule.body), rule.requires.as_ref(), rule.ensures.as_ref()] {
                term.into_iter().for_each(|term| term.visit(&mut see));
            }
        }
        used
    }
}

/// The sort that an operation on any sort has here, where `same` stands for that sort.
fn concrete(sort: SortId, same: SortId) -> SortId {
    if sort == SortId::SAME { same } else { sort }
}
