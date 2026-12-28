//! Proves claims about programs, such as what a loop does for every number of rounds.
//!
//! A claim says that a program which starts in one kind of configuration gets to another kind on
//! every path, or never ends. Its proof follows the program with unknown numbers. As soon as it has
//! made a step, it may use the claims themselves, this one included. So a claim about a loop
//! proves itself by going once around the loop, and is what others call a loop invariant.
//!
//! ```
//! use ferrule_language::Language;
//! use ferrule_prove::{Answer, Options, prove};
//!
//! let countdown = r#"
//!     module COUNTDOWN
//!       imports INT
//!       configuration <k> $PGM:Int </k>
//!       rule <k> N => N -Int 1 </k> requires N >Int 0
//!       claim <k> N => 0 </k> requires N >=Int 0
//!     endmodule
//! "#;
//! let countdown = Language::from_k("countdown.k", countdown, None)?;
//! let (_, proofs) = prove(&countdown.engine, Options::default(), &mut || false);
//! assert!(matches!(proofs[0].answer, Answer::Proved { .. }));
//! # Ok::<(), ferrule_language::Error>(())
//! ```
//!
//! `numbers` is what is known about unknown integers and Booleans, and how Z3 is asked about them.
//! `differences` says what has to be equal for two configurations to be the same. `proof` does the
//! rest.

mod differences;
mod numbers;
mod proof;

pub use proof::{Answer, GaveUp, Options, Proof, prove};
