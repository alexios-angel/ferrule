//! Whether the claims of a definition hold.

use crate::answers::{Settings, answer_type, solver, trusting};
use crate::check::detached;
use crate::language::{Language, Terms};
use crate::term::Term;
use ferrule_kore::Rule;
use ferrule_prove::{Answer, GaveUp, prove};
use pyo3::inspect::PyStaticExpr;
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyTuple};
use pyo3::{type_hint_identifier, type_hint_union};
use std::collections::HashMap;
use std::sync::Arc;

answer_type!(ProofAnswer, "Proved", "GaveUp");

/// The answers in the order of the claims, which a map in Rust would lose.
pub(crate) struct ProofAnswers<'py>(Bound<'py, PyDict>);

impl<'py> IntoPyObject<'py> for ProofAnswers<'py> {
    type Target = PyDict;
    type Output = Bound<'py, PyDict>;
    type Error = PyErr;
    const OUTPUT_TYPE: PyStaticExpr =
        <HashMap<String, ProofAnswer<'py>> as IntoPyObject<'py>>::OUTPUT_TYPE;

    fn into_pyobject(self, _: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        Ok(self.0)
    }
}

/// The answer about each claim, by the file and the line that it is in. A trusted claim has none,
/// because nobody has looked at it.
pub(crate) fn prove_all<'py>(
    py: Python<'py>,
    language: &Arc<Language>,
    settings: &Settings,
) -> PyResult<ProofAnswers<'py>> {
    let solver = solver(py)?;
    let options = settings.options(&solver);
    let options = ferrule_prove::Options { solver: options.solver, limits: options.limits };
    let engine = &language.engine;
    let (store, proofs) = detached(py, |interrupted| prove(engine, options, interrupted))?;
    let terms = Terms::new(language, store);
    let names = names(&engine.definition().claims);
    let answers = PyDict::new(py);
    for proof in proofs {
        if let Some(answer) = to_python(py, &terms, &names, proof.answer)? {
            answers.set_item(&names[proof.claim], answer)?;
        }
    }
    Ok(ProofAnswers(answers))
}

fn to_python<'py>(
    py: Python<'py>,
    terms: &Arc<Terms>,
    names: &[String],
    answer: Answer,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    match answer {
        Answer::Trusted => Ok(None),
        Answer::Proved { trusted } => {
            let trusted = trusted.into_iter().map(|claim| names[claim].clone());
            let class = py.import("ferrule._answers")?.getattr("Proved")?;
            class.call((), Some(&trusting(py, trusted)?)).map(Some)
        }
        Answer::GaveUp(why) => gave_up(py, terms, why).map(Some),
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

fn gave_up<'py>(py: Python<'py>, terms: &Arc<Terms>, why: GaveUp) -> PyResult<Bound<'py, PyAny>> {
    let named = PyDict::new(py);
    named.set_item("configuration", why.configuration.map(|term| Term::new(terms, term)))?;
    named.set_item("conditions", PyTuple::new(py, why.conditions)?)?;
    let class = py.import("ferrule._answers")?.getattr("GaveUp")?;
    class.call((why.reason, why.timed_out), Some(&named))
}
