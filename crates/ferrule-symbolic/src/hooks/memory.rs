//! Operations on memory.

use super::{Access, Context, width};
use crate::memory::{Chunk, MEMORY, Memory, Place, Start};
use ferrule_builtins::{Call, Outcome, Problem};
use ferrule_term::View;
use num_bigint::BigUint;
use std::sync::Arc;

impl Context {
    /// The memory after a call. Nothing is known of it, except for the function's own stack frame
    /// if that is private and the called function hasn't got an address in it.
    fn exchange(&mut self, call: &mut Call) -> Outcome {
        let old = self.memory_of(call.store, call.names, call.args[0])?;
        let mut new = self.memory_of(call.store, call.names, call.args[1])?;
        let mut given = Vec::new();
        for argument in call.store.parts(call.args[2]) {
            given.push(self.value(call.store, argument)?);
        }
        new.exchange(&old, &mut self.values, &mut self.aliasing, given)
            .map_err(|obstacle| self.obstacle(call, obstacle))?;
        let index = self.memory_index(new);
        Ok(Context::memory_term(call.store, call.sort, index))
    }

    pub(super) fn with_memory(&mut self, name: &str, call: &mut Call) -> Outcome {
        if name == "exchange" {
            return self.exchange(call);
        }
        let memory = self.memory_of(call.store, call.names, call.args[0])?;
        let address = self.argument(call, 1)?;
        if name == "load" {
            let (width, big) = (width(call, 2)?, known_bool(call, 3)?);
            if !width.is_multiple_of(8) {
                return Err(Problem::Undefined);
            }
            let place = Place::new(&mut self.values, address, width / 8);
            let value = memory
                .load(&mut self.values, &mut self.aliasing, place, big)
                .map_err(|obstacle| self.obstacle(call, obstacle))?;
            self.note(&memory, place, false);
            return Ok(self.bits_term(call.store, call.sort, value));
        }
        let (value, big) = match name {
            "store" => (self.argument(call, 2)?, known_bool(call, 3)?),
            _ => match call.store.view(call.args[2]) {
                View::Bytes([]) => return Ok(call.args[0]),
                View::Bytes(bytes) => {
                    let width = u32::try_from(8 * bytes.len()).map_err(|_| Problem::TooLarge)?;
                    (self.values.number(width, &BigUint::from_bytes_be(bytes)), true)
                }
                _ => return Err(Problem::Unknown),
            },
        };
        let width = self.values.width(value);
        if !width.is_multiple_of(8) {
            return Err(Problem::Undefined);
        }
        let place = Place::new(&mut self.values, address, width / 8);
        let written = memory
            .store(&mut self.values, &mut self.aliasing, Chunk { place, value, big })
            .map_err(|obstacle| self.obstacle(call, obstacle))?;
        self.note(&memory, place, true);
        let index = self.memory_index(written);
        Ok(Context::memory_term(call.store, call.sort, index))
    }

    fn note(&mut self, memory: &Memory, place: Place, is_write: bool) {
        if let Start::Input(name) = &memory.start
            && name.starts_with(MEMORY)
        {
            let memory = Arc::clone(name);
            self.pending.push(Access { memory, when: None, place, is_write });
        }
    }
}

fn known_bool(call: &Call, index: usize) -> Result<bool, Problem> {
    match call.store.view(call.args[index]) {
        View::Bool(value) => Ok(value),
        _ => Err(Problem::Unknown),
    }
}
