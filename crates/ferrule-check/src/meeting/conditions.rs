//! Conditions that hold whenever the programs meet, and memory that was used by then.

use super::{Learner, Limit, Seen};
use ferrule_symbolic::{Access, GaveUp, Place, ValueId, Values};
use std::collections::BTreeSet;

/// Only so many different limits, such as the length of an array, are compared with what changes.
const MOST_LIMITS: usize = 24;

/// Memory that the original has used on every way to get to a meeting point.
pub(super) struct Used {
    pub(super) access: Access,
    /// The address in each sample.
    addresses: Seen,
}

/// Finding memory that was used. Both programs can use it from now on.
impl Learner<'_, '_, '_> {
    pub(super) fn used(&mut self) -> Result<Vec<Used>, GaveUp> {
        let mut all: Vec<Vec<Access>> =
            self.samples.iter().map(|sample| sample.joint.original.accesses.clone()).collect();
        let values = &mut self.question.context.values;
        let is_fixed = |value| !values.mentions(value, &self.tag);
        // The first sample comes from outside of the loop.
        all[0].retain(|used| is_fixed(used.place.base) && used.when.is_none_or(is_fixed));
        let mut found = Vec::new();
        for access in in_all(&all) {
            let addresses = vec![access.place.address(values, 0); all.len()];
            found.push(Used { access, addresses });
        }
        for kind in kinds(&all[0]) {
            let last = |all: &Vec<Access>| all.iter().rfind(|used| is_alike(used, &kind)).cloned();
            if let Some(last) = all.iter().map(last).collect::<Option<Vec<Access>>>() {
                found.extend(self.moving(&last)?);
            }
        }
        Ok(found)
    }

    /// An access whose address changes in the same way as something that is known.
    fn moving(&mut self, last: &[Access]) -> Result<Option<Used>, GaveUp> {
        let values = &mut self.question.context.values;
        let addresses: Seen = last.iter().map(|used| used.place.address(values, 0)).collect();
        if addresses.iter().all(|&address| address == addresses[0]) {
            return Ok(None);
        }
        for index in self.likely(&addresses) {
            if let Some(address) = self.by_other(&addresses, index)? {
                let values = &mut self.question.context.values;
                let place = Place::new(values, address, last[0].place.size);
                return Ok(Some(Used { access: Access { place, ..last[0].clone() }, addresses }));
            }
        }
        Ok(None)
    }

    /// What the memory had at an address that was read, followed by what that is in each sample.
    fn contents(&mut self, used: &Used) -> Option<Seen> {
        let Access { memory, when: None, place, is_write: false } = &used.access else {
            return None;
        };
        let values = &mut self.question.context.values;
        let address = place.address(values, 0);
        let mut load = |address| {
            let start = Place::new(values, address, place.size);
            let bytes = (0..place.size).rev().map(|byte| {
                let address = start.address(values, byte);
                values.byte(memory, address)
            });
            let bytes: Vec<ValueId> = bytes.collect();
            values.join(&bytes)
        };
        Some([address].iter().chain(&used.addresses).map(|&address| load(address)).collect())
    }
}

/// The accesses that every sample has.
fn in_all(all: &[Vec<Access>]) -> BTreeSet<Access> {
    let everywhere = |used: &&Access| all.iter().all(|other| other.contains(used));
    all[0].iter().filter(everywhere).cloned().collect()
}

/// One of the accesses that always happen for each group of those that are alike.
fn kinds(all: &[Access]) -> Vec<Access> {
    let mut kinds: Vec<Access> = Vec::new();
    for access in all.iter().filter(|access| access.when.is_none()) {
        if !kinds.iter().any(|kind| is_alike(kind, access)) {
            kinds.push(access.clone());
        }
    }
    kinds
}

/// Whether two accesses differ only in the address.
fn is_alike(a: &Access, b: &Access) -> bool {
    let kind = |used: &Access| (used.when, used.place.size, used.is_write);
    a.memory == b.memory && kind(a) == kind(b)
}

/// A comparison of two values.
type Test = fn(&mut Values, ValueId, ValueId) -> ValueId;

/// Finding conditions that always hold.
impl Learner<'_, '_, '_> {
    pub(super) fn conditions(&mut self, used: &[Used]) -> Result<Vec<ValueId>, GaveUp> {
        let mut found = self.fixed_conditions()?;
        for used in used {
            if let Some(all) = self.contents(used) {
                let zero = self.question.context.values.small(self.width(&all), 0);
                self.compare(&all, zero, &mut found)?;
            }
        }
        let limits = self.all_limits();
        for (unknown, own) in self.unknowns.clone() {
            let all = [&[unknown][..], &own].concat();
            let bits = self.width(&all);
            let zero = self.question.context.values.small(bits, 0);
            let limits = limits.iter().filter(|limit| limit.bits == bits).map(|limit| limit.value);
            for limit in limits.chain([zero]) {
                self.compare_widened(&all, limit, &mut found)?;
            }
        }
        Ok(found)
    }

    /// The conditions of the first sample that have nothing to do with what changes.
    fn fixed_conditions(&mut self) -> Result<Vec<ValueId>, GaveUp> {
        let mut found = Vec::new();
        let count = self.samples.len();
        for condition in self.samples[0].joint.proposed.path.clone() {
            let is_fixed = !self.question.context.values.mentions(condition, &self.tag);
            if is_fixed && self.hold_all(&vec![condition; count])? {
                found.push(condition);
            }
        }
        Ok(found)
    }

    /// The same as `compare`, for a limit with as many bits or more.
    fn compare_widened(
        &mut self,
        all: &[ValueId],
        limit: ValueId,
        found: &mut Vec<ValueId>,
    ) -> Result<(), GaveUp> {
        let width = self.question.context.values.width(limit);
        self.widened(all, width).iter().try_for_each(|all| self.compare(all, limit, found))
    }

    fn hold_all(&mut self, conditions: &[ValueId]) -> Result<bool, GaveUp> {
        for (sample, &condition) in conditions.iter().enumerate() {
            if !self.always(sample, condition)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// What the changing values may be limited by.
    fn all_limits(&mut self) -> Vec<Limit> {
        let mut limits = self.limits.clone();
        for sample in &*self.samples {
            let values = &mut self.question.context.values;
            add_limits(values, &sample.joint.proposed.path, &self.tag, &mut limits);
        }
        limits
    }

    /// Compares an unknown value, which comes first and is followed by what it is in each sample,
    /// with something that stays the same.
    fn compare(
        &mut self,
        all: &[ValueId],
        limit: ValueId,
        found: &mut Vec<ValueId>,
    ) -> Result<(), GaveUp> {
        // In each row, the first one says more.
        const TESTS: [&[Test]; 5] = [
            &[|v, a, b| v.below_signed(a, b), |v, a, b| at_most(v, a, b, true)],
            &[|v, a, b| v.below_signed(b, a), |v, a, b| at_most(v, b, a, true)],
            &[|v, a, b| v.below(a, b), |v, a, b| at_most(v, a, b, false)],
            &[|v, a, b| v.below(b, a), |v, a, b| at_most(v, b, a, false)],
            &[|v, a, b| {
                let same = v.equal(a, b);
                v.not(same)
            }],
        ];
        for row in TESTS {
            let condition = self.first_of(row, all, limit)?;
            found.extend(condition.filter(|condition| !found.contains(condition)));
        }
        Ok(())
    }

    /// The first of some comparisons that always holds, for the unknown value.
    fn first_of(
        &mut self,
        tests: &[Test],
        all: &[ValueId],
        limit: ValueId,
    ) -> Result<Option<ValueId>, GaveUp> {
        for test in tests {
            let values = &mut self.question.context.values;
            let conditions: Vec<ValueId> =
                all.iter().map(|&value| test(values, value, limit)).collect();
            let is_new = values.as_number(conditions[0]).is_none();
            if is_new && self.hold_all(&conditions[1..])? {
                return Ok(Some(conditions[0]));
            }
        }
        Ok(None)
    }
}

/// Adds what stays the same in a loop and is compared there with a value that changes, which has the
/// tag in its name.
pub(crate) fn add_limits(
    values: &mut Values,
    conditions: &[ValueId],
    tag: &str,
    limits: &mut Vec<Limit>,
) {
    let mut found = Vec::new();
    for sides in values.comparisons(conditions) {
        for changing in values.unknowns_with(&sides, tag) {
            let bits = values.width(changing);
            let all = limits_for(values, changing, sides).into_iter();
            found.extend(all.map(|value| Limit { value, bits }));
        }
    }
    for limit in found {
        let is_new = !limits.contains(&limit) && !values.mentions(limit.value, tag);
        if is_new && limits.len() < MOST_LIMITS {
            limits.push(limit);
        }
    }
}

/// What limits a value that changes, if something that has to do with it is compared.
fn limits_for(values: &mut Values, changing: ValueId, [a, b]: [ValueId; 2]) -> Vec<ValueId> {
    let width = values.width(a);
    if !(8..=width).contains(&values.width(changing)) {
        return Vec::new();
    }
    // `x + 1 != n` compares x with n - 1.
    let distance = values.minus(a, b);
    let mut found = vec![a, b];
    for wide in [values.resize(changing, width), values.resize_signed(changing, width)] {
        found.extend([values.minus(wide, distance), values.plus(wide, distance)]);
    }
    found
}

fn at_most(values: &mut Values, a: ValueId, b: ValueId, signed: bool) -> ValueId {
    let more = if signed { values.below_signed(b, a) } else { values.below(b, a) };
    values.not(more)
}
