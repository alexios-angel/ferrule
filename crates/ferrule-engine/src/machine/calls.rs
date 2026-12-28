//! Calls, steps and limits.

use super::{End, Frame, Machine};
use crate::code::{Function, Instruction, Pc};
use crate::run::{Left, Limit, Limits, Stop};
use ferrule_term::{Store, TermId};
use std::time::Instant;

/// The memory is not cleaned up before a run uses this many bytes.
const LEAST_GARBAGE: usize = 1 << 20;
/// After this many rules, the time is looked at again.
pub(super) const ROUND: u64 = 1 << 12;

/// The size at which a store is cleaned up. That copies whatever is still needed, the terms of the
/// caller included, so the store has to grow to a multiple of its size first.
pub(super) fn next_cleanup(store: &Store, limits: Limits) -> usize {
    LEAST_GARBAGE.max(4 * store.bytes_used()).min(limits.memory / 2)
}

impl<'a> Machine<'a> {
    /// Starts a function whose arguments are on the stack.
    pub(super) fn enter(&mut self, function: u32) -> Result<(&'a [Instruction], Pc), Stop> {
        let Function { start, registers } = self.code.functions[function as usize];
        self.stack.resize(self.base + registers as usize, TermId::FALSE);
        self.collect()?;
        Ok((&self.code.instructions, start))
    }

    /// Ends the current function. Gives the place to go on at, or the result if there is none.
    pub(super) fn leave(&mut self) -> Result<(&'a [Instruction], Pc), TermId> {
        let result = self.pop();
        let Some(Frame { code, next, base, choices }) = self.frames.pop() else {
            return Err(result);
        };
        self.drop_choices(choices);
        self.stack.truncate(self.base);
        self.stack.push(result);
        self.base = base;
        Ok((code, next))
    }

    /// Moves the parts of the next configuration to the first registers.
    pub(super) fn start_step(&mut self) -> Result<(), Stop> {
        self.depth += 1;
        if let Some(unknowns) = self.unknowns.as_mut() {
            unknowns.stepped();
        }
        self.drop_choices(0);
        let next = self.stack.len() - self.parts;
        self.stack.copy_within(next.., 0);
        self.stack.truncate(next);
        if self.store.bytes_used() >= self.collect_at {
            // Whatever the last step has left in the registers isn't needed any more.
            self.stack[self.parts..].fill(TermId::FALSE);
            self.collect()?;
        }
        Ok(())
    }

    /// Ends a run in the configuration whose parts are in the first registers.
    pub(super) fn configuration(&mut self, finished: bool) -> End {
        let term = self.code.outline.build(self.store, &self.stack[..self.parts]);
        End::Configuration { term, finished }
    }

    /// Throws away the terms that nothing needs any more, once there are enough of them.
    fn collect(&mut self) -> Result<(), Stop> {
        if self.store.bytes_used() < self.collect_at {
            return Ok(());
        }
        let (entries, found) = (self.stack.len(), self.stack.len() + self.entries.len());
        self.stack.append(&mut self.entries);
        self.stack.append(&mut self.found);
        self.store.collect(self.kept, &mut self.stack, &mut self.spare);
        self.found = self.stack.split_off(found);
        self.entries = self.stack.split_off(entries);
        // While it is cleaned up, there are two copies of what is needed. So a store may only fill
        // half of the memory, and it has to have some room left afterwards.
        self.collect_at = next_cleanup(self.store, self.limits);
        if self.store.bytes_used() > self.limits.memory / 2 / 4 * 3 {
            Err(Stop::Limit(Limit::Memory))
        } else {
            Ok(())
        }
    }

    pub(crate) fn limits(&self) -> Limits {
        self.limits
    }

    /// How many steps this run may still take.
    pub(crate) fn left(&self) -> Left {
        let applied = self.limits.steps.saturating_sub(self.applied);
        Left { steps: self.most_depth - self.depth, applied }
    }

    /// Takes over a configuration from another store.
    pub(crate) fn take(&mut self, store: &Store, configuration: TermId) -> TermId {
        let mut configuration = [configuration];
        self.store.import(store, &mut configuration);
        configuration[0]
    }

    /// Counts steps that were taken elsewhere.
    pub(crate) fn pass(&mut self, before: Left, after: Left) {
        self.depth += before.steps - after.steps;
        self.applied += before.applied - after.applied;
    }

    pub(crate) fn check_limits(&mut self) -> Result<(), Stop> {
        let own = self.stack.len() * size_of::<TermId>() + self.frames.len() * size_of::<Frame>();
        if self.store.bytes_used() + own > self.limits.memory {
            return Err(Stop::Limit(Limit::Memory));
        }
        if self.applied > self.limits.steps {
            return Err(Stop::Limit(Limit::Steps));
        }
        self.next_check = (self.applied + ROUND).min(self.limits.steps.saturating_add(1));
        if self.deadline.is_some_and(|deadline| Instant::now() > deadline) {
            return Err(Stop::Limit(Limit::Time));
        }
        if (self.interrupted)() { Err(Stop::Interrupted) } else { Ok(()) }
    }
}
