//! Which sort a piece of Python data gets, depending on the place where it stands.

use ferrule_kore::{Definition, SortKind};
use ferrule_term::SortId;

/// The classes of Python data that become values.
#[derive(Clone, Copy)]
pub(crate) enum Class {
    Bool,
    Int,
    Str,
    Bytes,
    List,
    Set,
    Dict,
}

impl Class {
    const ALL: [Class; 7] =
        [Class::Bool, Class::Int, Class::Str, Class::Bytes, Class::List, Class::Set, Class::Dict];

    /// The name that Python has for it.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Class::Bool => "bool",
            Class::Int => "int",
            Class::Str => "str",
            Class::Bytes => "bytes",
            Class::List => "list",
            Class::Set => "set",
            Class::Dict => "dict",
        }
    }

    /// The sorts that can hold it. The second kind counts only where the first can't be.
    fn kinds(self) -> &'static [fn(SortKind) -> bool] {
        match self {
            Class::Bool => &[|kind| kind == SortKind::Bool],
            Class::Int => &[|kind| kind == SortKind::Int, |kind| matches!(kind, SortKind::Bits(_))],
            Class::Str => &[|kind| kind == SortKind::String, |kind| kind == SortKind::Words],
            Class::Bytes => &[|kind| kind == SortKind::Bytes],
            Class::List => &[|kind| matches!(kind, SortKind::List(_))],
            Class::Set => &[|kind| matches!(kind, SortKind::Set(_))],
            Class::Dict => &[|kind| matches!(kind, SortKind::Map(_))],
        }
    }
}

/// The sorts that some data can have in some place.
#[derive(Clone, Copy)]
pub(crate) enum Fitting {
    None,
    One(SortId),
    /// The first two of several.
    Several(SortId, SortId),
}

/// The answer for each place and class. A place is the sort that an argument has to have, and the
/// last one is a place where anything can be.
pub(crate) struct Places(Vec<[Fitting; Class::ALL.len()]>);

impl Places {
    pub(crate) fn new(definition: &Definition) -> Places {
        let places = sorts(definition).map(Some).chain([None]);
        let fitting = |place| Class::ALL.map(|class| fitting(definition, place, class));
        Places(places.map(fitting).collect())
    }

    pub(crate) fn fitting(&self, place: Option<SortId>, class: Class) -> Fitting {
        let index = place.map_or(self.0.len() - 1, |sort| sort.0 as usize);
        self.0[index][class as usize]
    }
}

fn sorts(definition: &Definition) -> impl Iterator<Item = SortId> {
    (0..).map(SortId).take(definition.sorts.len())
}

fn fitting(definition: &Definition, place: Option<SortId>, class: Class) -> Fitting {
    let belongs = |sort| place.is_none_or(|place| definition.is_subsort(sort, place));
    for fits in class.kinds() {
        let mut found =
            sorts(definition).filter(|&sort| fits(definition.sort(sort).kind) && belongs(sort));
        match (found.next(), found.next()) {
            (None, _) => {}
            (Some(sort), None) => return Fitting::One(sort),
            (Some(first), Some(second)) => return Fitting::Several(first, second),
        }
    }
    Fitting::None
}
