//! Reads the values in Z3's answer to `get-value`.

use num_bigint::BigUint;

/// The values of `((name #x01) ((f #x02) #b1) (c true))`, in order. The value is the last thing
/// between each pair of brackets.
pub(crate) fn values(text: &str) -> Option<Vec<BigUint>> {
    let inside = text.trim().strip_prefix('(')?.strip_suffix(')')?;
    let mut found = Vec::new();
    let (mut depth, mut start) = (0, 0);
    for (at, letter) in inside.char_indices() {
        match letter {
            '(' if depth == 0 => (depth, start) = (1, at + 1),
            '(' => depth += 1,
            ')' if depth == 1 => {
                found.push(number(inside[start..at].split_whitespace().last()?)?);
                depth = 0;
            }
            ')' => depth -= 1,
            _ => {}
        }
    }
    Some(found)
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
        assert_eq!(values("(error \"line 1\")"), Some(Vec::new()));
    }
}
