//! How each symbol is computed.

use ferrule_builtins::Builtin;
use ferrule_kore::{Definition, Role, Rule, Symbol};
use ferrule_term::SymbolId;
use std::collections::BTreeMap;

/// How an application of a symbol is computed.
#[derive(Clone, Copy)]
pub(crate) enum Way {
    /// It is a piece of data, so there is nothing to compute.
    Build,
    Builtin(&'static Builtin),
    /// By its rules, which are the function with this number.
    Rules(u32),
    /// Not at all. That only matters when a run gets there.
    Missing,
}

/// Decides how each symbol is computed. A built-in operation comes before the rules that K gives
/// for it, because those are only another way to say the same.
pub(crate) fn choose(
    definition: &Definition,
    equations: &BTreeMap<SymbolId, Vec<&Rule>>,
) -> Vec<Way> {
    let mut functions = 0..;
    let way = |(symbol, declared): (u32, &Symbol)| {
        let builtin = declared.hook.as_deref().and_then(ferrule_builtins::find);
        // Someone may have given its name to something else.
        let builtin = builtin.filter(|builtin| builtin.args == declared.args.len());
        match (declared.role, builtin) {
            (Role::Constructor | Role::Both, _) => Way::Build,
            (_, Some(builtin)) => Way::Builtin(builtin),
            _ if equations.contains_key(&SymbolId(symbol)) => {
                Way::Rules(functions.next().expect("there are enough numbers"))
            }
            _ => Way::Missing,
        }
    };
    (0..).zip(&definition.symbols).map(way).collect()
}
