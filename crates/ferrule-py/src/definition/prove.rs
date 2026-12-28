//! Whether the claims of a definition hold.

use super::answers::{answer_type, gave_up, to_python};
use crate::known::Part;
use crate::language::Language;
use crate::limits::detached;
use ferrule_kore::Rule;
use ferrule_prove::{Answer, prove};
use ferrule_symbolic::Options;
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

answer_type!(ProofAnswer, "Proved", "GaveUp");

/// The answers in the order of the claims, which a map in Rust would lose.
pub(crate) struct ProofAnswers<'py>(Bound<'py, PyAny>);

impl<'py> IntoPyObject<'py> for ProofAnswers<'py> {
    type Target = PyAny;
    type Output = Bound<'py, PyAny>;
    type Error = PyErr;
    const OUTPUT_TYPE: PyStaticExpr =
        <HashMap<String, ProofAnswer<'py>> as IntoPyObject<'py>>::OUTPUT_TYPE;

    fn into_pyobject(self, _: Python<'py>) -> PyResult<Bound<'py, PyAny>> {
        Ok(self.0)
    }
}

/// The answer about each claim, by the file and the line that it is in. A trusted claim has none,
/// because nobody has looked at it.
pub(crate) fn prove_all<'py>(
    py: Python<'py>,
    language: &Arc<Language>,
    options: Options,
) -> PyResult<ProofAnswers<'py>> {
    let options = ferrule_prove::Options { solver: options.solver, limits: options.limits };
    let engine = language.engine();
    let (store, proofs) = detached(py, |interrupted| prove(engine, options, interrupted))?;
    let names = names(&engine.definition().claims);
    let answers = proofs.into_iter().filter_map(|proof| {
        let answer = describe(proof.answer, &names)?;
        Some((Part::Text(names[proof.claim].clone()), answer))
    });
    to_python(py, language, &store, Part::Dict(answers.collect())).map(ProofAnswers)
}

fn describe(answer: Answer, names: &[String]) -> Option<Part> {
    match answer {
        Answer::Trusted => None,
        Answer::Proved { trusted } => {
            let trusted = trusted.into_iter().map(|claim| names[claim].clone());
            Some(Part::Object("Proved", Vec::new(), vec![("trusted", Part::texts(trusted))]))
        }
        Answer::GaveUp(why) => {
            let configuration = why.configuration.map_or(Part::None, Part::Term);
            let named =
                vec![("configuration", configuration), ("conditions", Part::texts(why.conditions))];
            Some(gave_up(why.reason, why.timed_out, named))
        }
    }
}

/// A name for each claim. Those that share a line get a number as well.
fn names(claims: &[Rule]) -> Vec<String> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    let name = |claim: &Rule| {
        let name = format!("{}:{}", claim.origin.file, claim.origin.line);
        let count = seen.entry(name.clone()).or_default();
        *count += 1;
        if *count == 1 { name } else { format!("{name} ({count})") }
    };
    claims.iter().map(name).collect()
}
