//! Recognises the shapes in which K writes rules as axioms.

use crate::attributes::Attributes;
use crate::definition::RuleKind;
use crate::from_kore::Problem;
use crate::syntax::{Pattern, PatternId, Patterns};

/// A rule taken apart, before its patterns become terms.
pub(crate) struct Axiom<'a> {
    pub(crate) kind: RuleKind,
    pub(crate) left: PatternId,
    /// The left side of a function rule is `f(X0, X1)`, and this says which pattern each variable
    /// stands for.
    pub(crate) arguments: Vec<(&'a str, PatternId)>,
    pub(crate) right: PatternId,
    /// The side condition, unless it is trivial.
    pub(crate) requires: Option<PatternId>,
    /// What holds afterwards, unless it is trivial.
    pub(crate) ensures: Option<PatternId>,
}

pub(crate) struct Shapes<'p, 'a> {
    pub(crate) patterns: &'p Patterns<'a>,
}

type Parts<'p, 'a> = (&'a str, &'p [PatternId]);

impl<'p, 'a> Shapes<'p, 'a> {
    /// Takes an axiom apart. A fact that isn't a rule gives nothing.
    pub(crate) fn axiom(
        &self,
        axiom: PatternId,
        attributes: Attributes,
    ) -> Result<Option<Axiom<'a>>, Problem> {
        match attributes.fact() {
            // `comm` on a rule asks for the same rule with the arguments swapped.
            Some(name) if self.is_rule(axiom) => {
                return Err((axiom, format!("the attribute '{name}' isn't supported on a rule")));
            }
            Some(_) => return Ok(None),
            None if self.is_injection_law(axiom) => return Ok(None),
            None => {}
        }
        let found = match self.application(axiom)? {
            ("\\rewrites", &[left, right]) => self.rewrite(left, right)?,
            ("\\implies", &[condition, equation]) if attributes.has("simplification") => {
                self.simplification(condition, equation)?
            }
            ("\\implies", &[condition, equation]) => self.equation(condition, equation)?,
            ("\\equals", &[left, right]) if attributes.has("symbol-overload") => Axiom {
                kind: RuleKind::Equation,
                left,
                arguments: Vec::new(),
                right,
                requires: None,
                ensures: None,
            },
            _ => return Err((axiom, "an axiom of this shape isn't supported".to_owned())),
        };
        Ok(Some(found))
    }

    fn rewrite(&self, left: PatternId, right: PatternId) -> Result<Axiom<'a>, Problem> {
        let [left, requires] = self.connective(left, "\\and")?;
        let [right, ensures] = self.connective(right, "\\and")?;
        Ok(Axiom {
            kind: RuleKind::Rewrite,
            left,
            arguments: Vec::new(),
            right,
            requires: self.predicate(requires)?,
            ensures: self.predicate(ensures)?,
        })
    }

    fn equation(&self, condition: PatternId, equation: PatternId) -> Result<Axiom<'a>, Problem> {
        let [left, right] = self.connective(equation, "\\equals")?;
        let [right, ensures] = self.connective(right, "\\and")?;
        let ensures = self.predicate(ensures)?;
        let (requires, arguments) = self.condition(condition)?;
        Ok(Axiom { kind: RuleKind::Equation, left, arguments, right, requires, ensures })
    }

    /// Its left side can be any term, so it is written with its patterns in place.
    fn simplification(
        &self,
        condition: PatternId,
        equation: PatternId,
    ) -> Result<Axiom<'a>, Problem> {
        let [left, right] = self.connective(equation, "\\equals")?;
        let [right, ensures] = self.connective(right, "\\and")?;
        Ok(Axiom {
            kind: RuleKind::Simplification,
            left,
            arguments: Vec::new(),
            right,
            requires: self.predicate(condition)?,
            ensures: self.predicate(ensures)?,
        })
    }

    fn application(&self, id: PatternId) -> Result<Parts<'p, 'a>, Problem> {
        match self.patterns.get(id) {
            Pattern::Application { symbol, args, .. } => Ok((symbol, args)),
            _ => Err((id, "expected a connective here".to_owned())),
        }
    }

    /// The two arguments of a connective.
    fn connective(&self, id: PatternId, wanted: &str) -> Result<[PatternId; 2], Problem> {
        match self.application(id)? {
            (symbol, &[a, b]) if symbol == wanted => Ok([a, b]),
            (symbol, _) => Err((id, format!("expected '{wanted}' here, found '{symbol}'"))),
        }
    }

    fn is_rule(&self, axiom: PatternId) -> bool {
        match self.application(axiom) {
            Ok(("\\rewrites", _)) => true,
            Ok(("\\implies", &[_, equation])) => {
                matches!(self.application(equation), Ok(("\\equals", _)))
            }
            _ => false,
        }
    }

    /// `inj{B, C}(inj{A, B}(x)) = inj{A, C}(x)`, which holds here because a term knows its sort.
    fn is_injection_law(&self, axiom: PatternId) -> bool {
        let Ok([left, _]) = self.connective(axiom, "\\equals") else { return false };
        matches!(self.application(left), Ok(("inj", _)))
    }

    /// A condition is `\top`, or says that a Boolean is true.
    fn predicate(&self, id: PatternId) -> Result<Option<PatternId>, Problem> {
        match self.application(id)? {
            ("\\top", _) => Ok(None),
            ("\\equals", &[condition, truth]) if self.is_true(truth) => Ok(Some(condition)),
            (symbol, _) => Err((id, format!("a condition with '{symbol}' isn't supported"))),
        }
    }

    fn is_true(&self, id: PatternId) -> bool {
        let Ok(("\\dv", &[text])) = self.application(id) else { return false };
        *self.patterns.get(text) == Pattern::String("true".into())
    }

    /// Splits the condition of a function rule into the side condition and what the arguments have
    /// to match. The part of an `owise` rule that says "no other rule applies" is left out: its
    /// priority says the same.
    #[allow(clippy::type_complexity, reason = "a name for this pair would say no more")]
    fn condition(
        &self,
        id: PatternId,
    ) -> Result<(Option<PatternId>, Vec<(&'a str, PatternId)>), Problem> {
        let [mut requires, mut rest] = self.connective(id, "\\and")?;
        if let ("\\not", _) = self.application(requires)? {
            [requires, rest] = self.connective(rest, "\\and")?;
        }
        let mut arguments = Vec::new();
        while let ("\\and", &[argument, others]) = self.application(rest)? {
            let [variable, pattern] = self.connective(argument, "\\in")?;
            let Pattern::Variable { name, .. } = self.patterns.get(variable) else {
                return Err((variable, "expected a variable here".to_owned()));
            };
            arguments.push((*name, pattern));
            rest = others;
        }
        match self.application(rest)? {
            ("\\top", _) => Ok((self.predicate(requires)?, arguments)),
            (symbol, _) => Err((rest, format!("expected '\\top' here, found '{symbol}'"))),
        }
    }
}
