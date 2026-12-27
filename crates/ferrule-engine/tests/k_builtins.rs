//! Computes every built-in operation on edge values, and compares each result with the real K's.

#[path = "common/builtins.rs"]
mod builtins;
mod common;

#[test]
fn builtins_give_what_k_gives() {
    builtins::check_builtins(&common::engine("builtins"));
}
