//! What the rules compute while a recording is made.

use super::Recording;
use crate::replay::values::{Called, Operand, Operation, Origin, Question};
use crate::unknowns::Unknowns;
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_term::{Int, Store, TermId, View};

impl Unknowns for Recording<'_> {
    fn apply(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        if ["MAP.", "LIST."].iter().any(|start| hook.starts_with(start)) && hook != "MAP.keys" {
            return operate(self, call.store, hook, call.args).ok_or(Problem::Unknown);
        }
        if let ("KEQUAL.eq" | "KEQUAL.ne", &[a, b]) = (hook, call.args) {
            let equal = self.are_equal(call.store, a, b).ok_or(Problem::Unknown)?;
            return Ok(TermId::from_bool(equal == (hook == "KEQUAL.eq")));
        }
        match self.apply_to_small(hook, call)? {
            Some(result) => Ok(result),
            None => self.call(hook, call).ok_or(Problem::Unknown),
        }
    }

    fn part(&mut self, hook: &'static str, call: &mut Call) -> Outcome {
        self.apply(hook, call)
    }

    /// Every comparison is decided at once, so there are no unknown Booleans.
    fn decide(&mut self, _: &Store, _: TermId) -> Option<bool> {
        None
    }
}

/// Computes an operation on a map or a list that isn't known. None if it can't be recorded.
fn operate(
    recording: &mut Recording,
    store: &mut Store,
    hook: &str,
    args: &[TermId],
) -> Option<TermId> {
    match (hook, args) {
        ("MAP.in_keys", &[key, map]) => {
            let found = recording.lookup(store, map, key)?.is_some();
            Some(TermId::from_bool(found))
        }
        ("MAP.lookup", &[map, key]) => recording.lookup(store, map, key)?,
        ("MAP.update", &[map, key, value]) => {
            let (map, key) = (recording.map(store, map)?, recording.key(store, key)?);
            let value = recording.whole(store, value)?;
            let changed = recording.put(store, map, key, value)?;
            Some(recording.form(store, changed))
        }
        ("MAP.remove", &[map, key]) => {
            let (map, key) = (recording.map(store, map)?, recording.key(store, key)?);
            let changed = recording.take(store, map, key)?;
            Some(recording.form(store, changed))
        }
        ("MAP.concat", &[a, b]) => recording.join_maps(store, a, b),
        ("MAP.size" | "LIST.size", &[of]) => {
            let of = recording.whole(store, of)?;
            recording.size(store, of)
        }
        ("LIST.get", &[list, place]) => {
            let View::Int(Int::Small(place)) = store.view(place) else { return None };
            recording.item(store, list, place)
        }
        ("LIST.range", &[list, front, back]) => {
            let end = |end| match store.view(end) {
                View::Int(Int::Small(end)) => usize::try_from(end).ok(),
                _ => None,
            };
            let (front, back) = (end(front)?, end(back)?);
            recording.range(store, list, front, back)
        }
        ("LIST.concat", &[a, b]) => recording.concat(store, a, b),
        _ => None,
    }
}

impl Recording<'_> {
    /// Computes an operation on two small integers. None if it isn't one of these.
    fn apply_to_small(&mut self, hook: &str, call: &mut Call) -> Result<Option<TermId>, Problem> {
        let &[a, b] = call.args else { return Ok(None) };
        let both = (Recording::single(call.store, a), Recording::single(call.store, b));
        let (Some(a), Some(b)) = both else { return Ok(None) };
        if !self.is_integer(a) || !self.is_integer(b) {
            return Ok(None);
        }
        if let Some(operation) = Operation::of(hook) {
            let value = self.compute(call.store, operation, a, b)?;
            return Ok(value.map(|value| self.unread(call.store, self.int, value)));
        }
        let (question, wanted) = match hook {
            "INT.eq" => (Question::Equal(a, b), true),
            "INT.ne" => (Question::Equal(a, b), false),
            "INT.lt" => (Question::Less(a, b), true),
            "INT.ge" => (Question::Less(a, b), false),
            "INT.gt" => (Question::Less(b, a), true),
            "INT.le" => (Question::Less(b, a), false),
            _ => return Ok(None),
        };
        let answer = self.is_true(call.store, question);
        Ok(Some(TermId::from_bool(answer == wanted)))
    }

    /// Computes with two small integers. None if the result isn't one.
    fn compute(
        &mut self,
        store: &mut Store,
        operation: Operation,
        a: Operand,
        b: Operand,
    ) -> Result<Option<u32>, Problem> {
        let is_zero = Question::Equal(b, Operand::Known(0));
        if operation.divides() && self.is_true(store, is_zero) {
            return Err(Problem::Undefined);
        }
        let value = self.value(store, Origin::Computed(operation, [a, b]));
        Ok(self.is_true(store, Question::Fits(Operand::Value(value))).then_some(value))
    }

    /// Computes a built-in operation on terms.
    fn call(&mut self, hook: &'static str, call: &mut Call) -> Option<TermId> {
        // These depend on nothing else than their arguments.
        let is_pure = ["INT.", "STRING."].iter().any(|start| hook.starts_with(start));
        if !is_pure && !matches!(hook, "MAP.keys" | "SET.in") {
            return None;
        }
        let args = call.args.iter().map(|&arg| self.whole(call.store, arg));
        let args = args.collect::<Option<Vec<Operand>>>()?;
        if let ("SET.in", Some(&Origin::Called(Called { hook: "MAP.keys", .. }, ref map))) =
            (hook, args.last().and_then(|&set| self.origin(set)))
        {
            let map = map[0];
            let map = self.form(call.store, map);
            return operate(self, call.store, "MAP.in_keys", &[call.args[0], map]);
        }
        ferrule_builtins::find(hook)?;
        let (sort, width) = (call.sort, call.width);
        let value = self.value(call.store, Origin::Called(Called { hook, sort, width }, args));
        if !self.is_true(call.store, Question::Fits(Operand::Value(value))) {
            return None;
        }
        let result = self.now_term(call.store, Operand::Value(value));
        Some(match call.store.view(result) {
            View::Int(_) | View::Bool(_) => self.found(call.store, sort, value),
            _ => self.unknown(call.store, sort, value),
        })
    }

    /// Whether two terms are equal. That may depend on several integers inside them.
    fn are_equal(&mut self, store: &mut Store, a: TermId, b: TermId) -> Option<bool> {
        if a == b || !store.may_be_equal(a, b) {
            return Some(a == b);
        }
        if let [View::App { args, .. }, View::App { args: others, .. }] =
            [a, b].map(|it| store.view(it))
        {
            let (args, others) = (args.to_vec(), others.to_vec());
            let mut pairs = args.into_iter().zip(others);
            // The first difference is enough. So is the first pair about which nothing can be said.
            let end = pairs.find_map(|(a, b)| match self.are_equal(store, a, b) {
                Some(true) => None,
                other => Some(other),
            });
            return end.unwrap_or(Some(true));
        }
        let (a, b) = (self.whole(store, a)?, self.whole(store, b)?);
        let question = match (self.integer(store, a), self.integer(store, b)) {
            (Some(a), Some(b)) => Question::Equal(a, b),
            _ => Question::Same(a, b),
        };
        Some(self.is_true(store, question))
    }
}
