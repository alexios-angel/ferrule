//! Random rules and configurations, with an expression, a map, a set and a list.
//!
//! A pair of two values is a value itself: `pair` has a second form for them, `pairVal`, as K gives
//! to overloaded syntax.

use crate::plain::variables;
use ferrule_kore::{Definition, SortKind};
use ferrule_term::{Store, SymbolId, TermId};
use proptest::collection::vec;
use proptest::prelude::*;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

const SIGNATURE: &str = r#"
  sort SortTop{} []
  sort SortK{} []
  sort SortKItem{} []
  sort SortExp{} []
  sort SortVal{} []
  hooked-sort SortBool{} [hook{}("BOOL.Bool")]
  hooked-sort SortInt{} [hook{}("INT.Int")]
  hooked-sort SortMap{} [concat{}(Lblmaps{}()), element{}(Lblentry{}()), hook{}("MAP.Map"), unit{}(LblnoMap{}())]
  hooked-sort SortSet{} [concat{}(Lblsets{}()), element{}(Lblmember{}()), hook{}("SET.Set"), unit{}(LblnoSet{}())]
  hooked-sort SortList{} [concat{}(Lbllists{}()), element{}(Lblitem{}()), hook{}("LIST.List"), unit{}(LblnoList{}())]
  symbol inj{From, To}(From) : To [sortInjection{}()]
  symbol Lbltop{}(SortExp{}, SortMap{}, SortSet{}, SortList{}) : SortTop{} [constructor{}()]
  symbol Lbla{}() : SortExp{} [constructor{}()]
  symbol Lblpair{}(SortExp{}, SortExp{}) : SortExp{} [constructor{}()]
  symbol Lblb{}() : SortVal{} [constructor{}()]
  symbol Lblboxed{}(SortVal{}) : SortVal{} [constructor{}()]
  symbol LblpairVal{}(SortVal{}, SortVal{}) : SortVal{} [constructor{}()]
  symbol kseq{}(SortKItem{}, SortK{}) : SortK{} [constructor{}()]
  symbol dotk{}() : SortK{} [constructor{}()]
  symbol LblisVal{}(SortK{}) : SortBool{} [function{}()]
  hooked-symbol LblnoMap{}() : SortMap{} [function{}(), hook{}("MAP.unit")]
  hooked-symbol Lblentry{}(SortKItem{}, SortKItem{}) : SortMap{} [function{}(), hook{}("MAP.element")]
  hooked-symbol Lblmaps{}(SortMap{}, SortMap{}) : SortMap{} [function{}(), hook{}("MAP.concat")]
  hooked-symbol LblnoSet{}() : SortSet{} [function{}(), hook{}("SET.unit")]
  hooked-symbol Lblmember{}(SortKItem{}) : SortSet{} [function{}(), hook{}("SET.element")]
  hooked-symbol Lblsets{}(SortSet{}, SortSet{}) : SortSet{} [function{}(), hook{}("SET.concat")]
  hooked-symbol LblnoList{}() : SortList{} [function{}(), hook{}("LIST.unit")]
  hooked-symbol Lblitem{}(SortKItem{}) : SortList{} [function{}(), hook{}("LIST.element")]
  hooked-symbol Lbllists{}(SortList{}, SortList{}) : SortList{} [function{}(), hook{}("LIST.concat")]
  hooked-symbol Lblequal{}(SortKItem{}, SortKItem{}) : SortBool{} [function{}(), hook{}("KEQUAL.eq")]
  hooked-symbol Lblless{}(SortInt{}, SortInt{}) : SortBool{} [function{}(), hook{}("INT.lt")]
  hooked-symbol Lblnot{}(SortBool{}) : SortBool{} [function{}(), hook{}("BOOL.not")]
  hooked-symbol Lblboth{}(SortBool{}, SortBool{}) : SortBool{} [function{}(), hook{}("BOOL.and")]
  axiom{R} \top{R}() [subsort{SortInt{}, SortVal{}}()]
  axiom{R} \top{R}() [subsort{SortVal{}, SortExp{}}()]
  axiom{R} \top{R}() [subsort{SortExp{}, SortKItem{}}()]
  axiom{R} \equals{SortExp{}, R}(
    Lblpair{}(inj{SortVal{}, SortExp{}}(K0:SortVal{}), inj{SortVal{}, SortExp{}}(K1:SortVal{})),
    inj{SortVal{}, SortExp{}}(LblpairVal{}(K0:SortVal{}, K1:SortVal{}))
  ) [symbol-overload{}(Lblpair{}(), LblpairVal{}())]
  axiom{R} \implies{R}(
    \and{R}(\top{R}(), \and{R}(
      \in{SortK{}, R}(X0:SortK{}, kseq{}(inj{SortVal{}, SortKItem{}}(VarV:SortVal{}), dotk{}())),
      \top{R}())),
    \equals{SortBool{}, R}(LblisVal{}(X0:SortK{}),
      \and{SortBool{}}(\dv{SortBool{}}("true"), \top{SortBool{}}()))) []
  axiom{R} \implies{R}(
    \and{R}(\top{R}(), \and{R}(\in{SortK{}, R}(X0:SortK{}, VarK:SortK{}), \top{R}())),
    \equals{SortBool{}, R}(LblisVal{}(X0:SortK{}),
      \and{SortBool{}}(\dv{SortBool{}}("false"), \top{SortBool{}}()))) [owise{}()]
"#;

/// The definition without rules, to build patterns with.
pub static BLANK: LazyLock<Definition> = LazyLock::new(|| definition(""));

pub fn definition(rules: &str) -> Definition {
    let text = format!("[]\nmodule TEST\n{SIGNATURE}\n{rules}endmodule []\n");
    Definition::from_kore("test.kore", &text).unwrap_or_else(|error| panic!("{error}\n{rules}"))
}

pub fn symbol(name: &str) -> SymbolId {
    let own = BLANK.find_symbol(&format!("Lbl{name}{{}}"));
    own.or_else(|| BLANK.find_symbol(&format!("{name}{{}}"))).expect("the signature has it")
}

/// A pattern for an expression. A number says which variable of its kind is meant.
#[derive(Clone, Debug)]
pub enum Exp {
    Any(usize),
    A,
    Pair(Box<Exp>, Box<Exp>),
    /// `PATTERN #as VARIABLE`
    Named(Box<Exp>, usize),
    Value(Val),
}

/// A pattern for something of the smaller sort.
#[derive(Clone, Debug)]
pub enum Val {
    Any(usize),
    AnyInt(usize),
    B,
    Int(i64),
    Boxed(Box<Val>),
    Pair(Box<Val>, Box<Val>),
}

/// The pattern of a configuration, or its right side.
#[derive(Clone, Debug)]
pub struct Side {
    pub exp: Exp,
    pub map: (Vec<(Exp, Exp)>, bool),
    pub set: (Vec<Exp>, bool),
    /// What is before and behind the variable for the rest. If there is none, only the first.
    pub list: (Vec<Exp>, bool, Vec<Exp>),
}

#[derive(Clone, Debug)]
pub enum Condition {
    Always,
    Equal(Exp, Exp),
    Less(Val, Val),
    /// Whether an expression is a value.
    IsVal(Exp, bool),
    Both(Box<Condition>, Box<Condition>),
}

#[derive(Clone, Debug)]
pub struct RandomRule {
    pub left: Side,
    pub right: Side,
    pub requires: Condition,
    pub priority: u32,
}

pub fn val() -> impl Strategy<Value = Val> + Clone {
    let leaf = prop_oneof![
        (0..2usize).prop_map(Val::Any),
        (0..2usize).prop_map(Val::AnyInt),
        Just(Val::B),
        (0..3i64).prop_map(Val::Int),
    ];
    leaf.prop_recursive(2, 3, 2, |inner| {
        prop_oneof![
            inner.clone().prop_map(|val| Val::Boxed(Box::new(val))),
            (inner.clone(), inner).prop_map(|(a, b)| Val::Pair(Box::new(a), Box::new(b))),
        ]
    })
}

pub fn exp() -> impl Strategy<Value = Exp> + Clone {
    let leaf = prop_oneof![
        3 => (0..3usize).prop_map(Exp::Any),
        1 => Just(Exp::A),
        3 => val().prop_map(Exp::Value),
    ];
    leaf.prop_recursive(2, 6, 2, |inner| {
        prop_oneof![
            4 => (inner.clone(), inner.clone())
                .prop_map(|(a, b)| Exp::Pair(Box::new(a), Box::new(b))),
            1 => (inner, 0..3usize).prop_map(|(exp, name)| Exp::Named(Box::new(exp), name)),
        ]
    })
}

pub fn side(item: impl Strategy<Value = Exp> + Clone) -> impl Strategy<Value = Side> {
    (
        exp(),
        (vec((item.clone(), item.clone()), 0..3), any::<bool>()),
        (vec(item.clone(), 0..3), any::<bool>()),
        (vec(item.clone(), 0..3), any::<bool>(), vec(item, 0..2)),
    )
        .prop_map(|(exp, map, set, list)| Side { exp, map, set, list })
}

fn condition() -> impl Strategy<Value = Condition> {
    let leaf = prop_oneof![
        3 => Just(Condition::Always),
        1 => (exp(), exp()).prop_map(|(a, b)| Condition::Equal(a, b)),
        1 => (val(), val()).prop_map(|(a, b)| Condition::Less(a, b)),
        2 => ((0..3usize).prop_map(Exp::Any), any::<bool>())
            .prop_map(|(exp, is)| Condition::IsVal(exp, is)),
        1 => (exp(), any::<bool>()).prop_map(|(exp, is)| Condition::IsVal(exp, is)),
    ];
    leaf.prop_recursive(1, 2, 2, |inner| {
        (inner.clone(), inner).prop_map(|(a, b)| Condition::Both(Box::new(a), Box::new(b)))
    })
}

pub fn rule(item: impl Strategy<Value = Exp> + Clone) -> impl Strategy<Value = RandomRule> {
    let priority = prop::sample::select(vec![49, 50, 50, 50, 200]);
    (side(item.clone()), side(item), condition(), priority).prop_map(
        |(left, right, requires, priority)| RandomRule { left, right, requires, priority },
    )
}

/// Rules whose left sides differ from the first one in a single part, so that several of them may fit
/// the same configuration.
pub fn similar_rules(
    item: impl Strategy<Value = Exp> + Clone,
) -> impl Strategy<Value = Vec<RandomRule>> {
    (rule(item.clone()), vec((rule(item), 0..4usize), 0..4)).prop_map(|(first, others)| {
        let mut rules = vec![first.clone()];
        for (other, part) in others {
            let mut left = first.left.clone();
            match part {
                0 => left.exp = other.left.exp,
                1 => left.map = other.left.map,
                2 => left.set = other.left.set,
                _ => left.list = other.left.list,
            }
            rules.push(RandomRule { left, ..other });
        }
        rules
    })
}

/// Turns the pieces above into terms.
pub struct Builder<'s> {
    pub store: &'s mut Store,
    /// On a right side, the variables that the left side has. Others become constants.
    pub allowed: Option<HashSet<TermId>>,
}

impl Builder<'_> {
    fn app(&mut self, name: &str, args: &[TermId]) -> TermId {
        self.store.app(symbol(name), args)
    }

    fn variable(&mut self, sort: &str, name: &str, otherwise: Exp) -> TermId {
        let sort = BLANK.find_sort(&format!("Sort{sort}{{}}")).expect("the signature has it");
        let variable = self.store.unknown(sort, &format!("Var{name}"), 0);
        match &self.allowed {
            Some(allowed) if !allowed.contains(&variable) => self.exp(&otherwise),
            _ => variable,
        }
    }

    fn val(&mut self, val: &Val) -> TermId {
        match val {
            Val::Any(which) => self.variable("Val", &format!("V{which}"), Exp::Value(Val::B)),
            Val::AnyInt(which) => {
                self.variable("Int", &format!("I{which}"), Exp::Value(Val::Int(0)))
            }
            Val::B => self.app("b", &[]),
            Val::Int(value) => self.store.small_int(*value),
            Val::Boxed(inner) => {
                let inner = self.val(inner);
                self.app("boxed", &[inner])
            }
            Val::Pair(a, b) => {
                let (a, b) = (self.val(a), self.val(b));
                self.app("pairVal", &[a, b])
            }
        }
    }

    pub fn exp(&mut self, exp: &Exp) -> TermId {
        match exp {
            Exp::Any(which) => self.variable("Exp", &format!("E{which}"), Exp::A),
            Exp::A => self.app("a", &[]),
            Exp::Pair(a, b) => {
                let (a, b) = (self.exp(a), self.exp(b));
                self.app("pair", &[a, b])
            }
            Exp::Named(inner, _) if self.allowed.is_some() => self.exp(inner),
            Exp::Named(inner, name) => {
                let (inner, name) = (self.exp(inner), self.exp(&Exp::Any(*name)));
                self.store.app(BLANK.both, &[inner, name])
            }
            Exp::Value(val) => self.val(val),
        }
    }

    /// Puts parts together with a symbol for two of them.
    pub fn join(&mut self, unit: &str, concat: &str, parts: &[TermId]) -> TermId {
        match parts {
            [] => self.app(unit, &[]),
            [first, others @ ..] => {
                others.iter().fold(*first, |all, &part| self.app(concat, &[all, part]))
            }
        }
    }

    /// The variable for the rest of a collection, if it may be used.
    fn rest(&mut self, wanted: bool, sort: &str) -> Option<TermId> {
        let sort_id = BLANK.find_sort(&format!("Sort{sort}{{}}")).expect("the signature has it");
        let rest = self.store.unknown(sort_id, &format!("VarRest{sort}"), 0);
        let allowed = self.allowed.as_ref().is_none_or(|allowed| allowed.contains(&rest));
        (wanted && allowed).then_some(rest)
    }

    pub fn side(&mut self, side: &Side) -> TermId {
        let exp = self.exp(&side.exp);
        let mut entries = Vec::new();
        for (key, value) in &side.map.0 {
            let (key, value) = (self.exp(key), self.exp(value));
            entries.push(self.app("entry", &[key, value]));
        }
        entries.extend(self.rest(side.map.1, "Map"));
        let map = self.join("noMap", "maps", &entries);
        let mut items = Vec::new();
        for item in &side.set.0 {
            let item = self.exp(item);
            items.push(self.app("member", &[item]));
        }
        items.extend(self.rest(side.set.1, "Set"));
        let set = self.join("noSet", "sets", &items);
        let mut items = Vec::new();
        for item in &side.list.0 {
            let item = self.exp(item);
            items.push(self.app("item", &[item]));
        }
        if let Some(rest) = self.rest(side.list.1, "List") {
            items.push(rest);
            for item in &side.list.2 {
                let item = self.exp(item);
                items.push(self.app("item", &[item]));
            }
        }
        let list = self.join("noList", "lists", &items);
        self.app("top", &[exp, map, set, list])
    }

    fn condition(&mut self, condition: &Condition) -> TermId {
        match condition {
            Condition::Always => TermId::TRUE,
            Condition::Equal(a, b) => {
                let (a, b) = (self.exp(a), self.exp(b));
                self.app("equal", &[a, b])
            }
            Condition::Less(a, b) => {
                let (a, b) = (self.val(a), self.val(b));
                let int = |store: &Store, term| {
                    BLANK.sort(BLANK.sort_of(store, term)).kind == SortKind::Int
                };
                let zero = self.store.small_int(0);
                let a = if int(self.store, a) { a } else { zero };
                let b = if int(self.store, b) { b } else { zero };
                self.app("less", &[a, b])
            }
            Condition::IsVal(exp, is) => {
                let (item, end) = (self.exp(exp), self.app("dotk", &[]));
                let sequence = self.app("kseq", &[item, end]);
                let answer = self.app("isVal", &[sequence]);
                if *is { answer } else { self.app("not", &[answer]) }
            }
            Condition::Both(a, b) => {
                let (a, b) = (self.condition(a), self.condition(b));
                self.app("both", &[a, b])
            }
        }
    }
}

/// A rule as K would write it.
pub fn write_rule(rule: &RandomRule) -> String {
    let store = &mut Store::above(Arc::clone(&BLANK.store));
    let left = Builder { store, allowed: None }.side(&rule.left);
    let mut allowed = HashSet::new();
    variables(store, left, &mut allowed);
    let mut builder = Builder { store, allowed: Some(allowed) };
    let (right, requires) = (builder.side(&rule.right), builder.condition(&rule.requires));
    let print = |term| BLANK.print(store, term).to_string();
    let condition = match requires {
        TermId::TRUE => "\\top{SortTop{}}()".to_owned(),
        _ => format!(
            "\\equals{{SortBool{{}}, SortTop{{}}}}({}, \\dv{{SortBool{{}}}}(\"true\"))",
            print(requires)
        ),
    };
    format!(
        "  axiom{{}} \\rewrites{{SortTop{{}}}}(\\and{{SortTop{{}}}}({}, {condition}), \
         \\and{{SortTop{{}}}}({}, \\top{{SortTop{{}}}}())) [priority{{}}(\"{}\")]\n",
        print(left),
        print(right),
        rule.priority
    )
}
