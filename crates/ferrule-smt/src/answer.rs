//! Reads the values in Z3's answer to `get-value`.

use chumsky::prelude::*;
use num_bigint::BigUint;

/// The values of `((name #x01) ((f #x02) #b1) (c true))`, in order.
pub(crate) fn values(text: &str) -> Option<Vec<BigUint>> {
    let word = none_of("() ").repeated().at_least(1).to_slice();
    // What was asked for comes first. It doesn't matter, because the answers keep the order.
    let question = recursive(|part| {
        let parts = part.repeated().delimited_by(just('('), just(')'));
        word.ignored().or(parts).padded()
    });
    let answer = question.ignore_then(word).delimited_by(just('('), just(')')).padded();
    let answers = answer.map(number).repeated().collect::<Option<_>>();
    let all = answers.delimited_by(just::<_, &str, extra::Default>('('), just(')'));
    all.parse(text.trim()).into_output()?
}

fn number(word: &str) -> Option<BigUint> {
    match word {
        "true" => Some(BigUint::from(1u32)),
        "false" => Some(BigUint::ZERO),
        _ => match word.split_at_checked(2)? {
            ("#x", digits) => BigUint::parse_bytes(digits.as_bytes(), 16),
            ("#b", digits) => BigUint::parse_bytes(digits.as_bytes(), 2),
            _ => None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::values;

    #[test]
    fn values_are_read_in_order() {
        let found = values("((a #x0f) ((m #x00000001) #b101) (c true))").unwrap();
        assert_eq!(found, [15u32, 5, 1].map(Into::into));
        assert_eq!(values("((a (_ bv5 8)))"), None);
        assert_eq!(values("(error \"line 1\")"), None);
    }
}
