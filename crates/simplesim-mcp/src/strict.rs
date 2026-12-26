//! The newer tools (shells and beams, 0.9.6) refuse what they would not read: unknown keys and
//! empty lists, with the key that was probably meant. Older tools keep their behaviour.

use serde_json::Value;

/// Keys that go with a call without being one of its arguments: a script step's name and the
/// words of a suggestion.
pub(crate) const ALONG: [&str; 3] = ["step", "reason", "summary"];

/// The key of `keys` that `wrong` was probably meant to be.
fn meant<'a>(wrong: &str, keys: &[&'a str]) -> Option<&'a str> {
    let low = wrong.to_lowercase();
    (keys.iter().find(|k| k.to_lowercase() == low))
        .or_else(|| {
            keys.iter()
                .find(|k| low.len() > 2 && (k.starts_with(&low) || low.starts_with(**k)))
        })
        .or_else(|| keys.iter().find(|k| one_slip(&low, k)))
        .copied()
}

/// True when one letter added, left out, changed or two swapped turn one word into the other.
fn one_slip(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[same..], &b[same..]);
    let tail = |x: &[char], y: &[char], i: usize, j: usize| {
        x.len() >= i && y.len() >= j && x[i..] == y[j..]
    };
    a != b
        && (tail(x, y, 1, 1)
            || tail(x, y, 1, 0)
            || tail(x, y, 0, 1)
            || (x.len() >= 2 && y.len() >= 2 && x[0] == y[1] && x[1] == y[0] && x[2..] == y[2..]))
}

/// Refuses a key of the object `v` that is not in `keys`. `what` names the thing that reads it.
pub(crate) fn only_keys(v: &Value, what: &str, keys: &[&str]) -> Result<(), String> {
    let Some(object) = v.as_object() else {
        return Ok(());
    };
    let Some(wrong) = object.keys().find(|k| !keys.contains(&k.as_str())) else {
        return Ok(());
    };
    let hint = meant(wrong, keys).map_or_else(String::new, |k| format!(" Did you mean \"{k}\"?"));
    let list: Vec<String> = (keys.iter())
        .filter(|k| !ALONG.contains(k))
        .map(|k| format!("\"{k}\""))
        .collect();
    Err(format!(
        "{what} does not read \"{wrong}\".{hint} It reads: {}.",
        list.join(", ")
    ))
}

/// Refuses an empty list as the value of one of `keys` of `v`.
pub(crate) fn no_empty_lists(v: &Value, keys: &[&str]) -> Result<(), String> {
    match (keys.iter()).find(|k| v[**k].as_array().is_some_and(Vec::is_empty)) {
        Some(k) => Err(format!(
            "\"{k}\" is an empty list. Name at least one, or leave \"{k}\" out."
        )),
        None => Ok(()),
    }
}

/// Checks a call of the tool with definition `def` (of `tools/list`): only its arguments.
pub(crate) fn tool_keys(def: &Value, args: &Value) -> Result<(), String> {
    let name = def["name"].as_str().unwrap_or("This tool");
    let mut keys: Vec<&str> = (def["inputSchema"]["properties"].as_object())
        .map(|p| p.keys().map(String::as_str).collect())
        .unwrap_or_default();
    keys.extend(ALONG);
    only_keys(args, name, &keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_key_that_was_meant_is_named() {
        for (wrong, right) in [
            ("X", "x"),
            ("positon", "position"),
            ("hinge", "hinge_a"),
            ("posiiton", "position"),
            ("thicknes", "thickness"),
        ] {
            assert_eq!(
                meant(wrong, &["x", "position", "hinge_a", "thickness"]),
                Some(right),
                "{wrong}"
            );
        }
        assert_eq!(meant("colour", &["x", "position"]), None);
        assert!(only_keys(&json!({"x": 1}), "A point", &["x"]).is_ok());
    }
}
