//! Version numbers and ranges the way Fabric Loader reads them.

use serde_json::Value;
use std::cmp::Ordering;

/// "1.14.4+kotlin.2.5.0" -> "1.14.4", "v3.1.6" -> "3.1.6"
fn plain(version: &str) -> &str {
    let v = version.trim();
    let v = v.strip_prefix(['v', 'V']).unwrap_or(v);
    v.split('+').next().unwrap_or(v)
}

/// "1.12.1-beta+26.2" -> 1, 12, 1; nothing when it isn't a version of that form
fn numbers(version: &str) -> Option<Vec<u32>> {
    let v = plain(version);
    v.split('-').next().unwrap_or(v).split('.').map(|part| part.parse().ok()).collect()
}

fn number(parts: &[u32], i: usize) -> u32 {
    parts.get(i).copied().unwrap_or(0)
}

/// For what isn't in the usual form: runs of digits by value, everything else as text
fn compare_loosely(a: &str, b: &str) -> Ordering {
    fn sections(v: &str) -> Vec<(bool, &str)> {
        let mut out: Vec<(bool, &str)> = Vec::new();
        let mut start = 0;
        let mut kind = None;
        for (i, c) in v.char_indices() {
            let digit = c.is_ascii_digit();
            if kind.is_some_and(|k| k != digit) {
                out.push((!digit, &v[start..i]));
                start = i;
            }
            kind = Some(digit);
        }
        if let Some(k) = kind {
            out.push((k, &v[start..]));
        }
        out
    }
    let (sa, sb) = (sections(a), sections(b));
    for (x, y) in sa.iter().zip(&sb) {
        let order = match (x.0, y.0) {
            (true, true) => {
                let (nx, ny) = (x.1.trim_start_matches('0'), y.1.trim_start_matches('0'));
                nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny))
            }
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => x.1.cmp(y.1),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    sa.len().cmp(&sb.len())
}

/// The way Fabric orders versions: 1.3 is 1.3.0, a pre-release comes before its release, and "1.3.0-" (in ranges) comes
/// before all pre-releases of 1.3.0. Build metadata doesn't count.
#[must_use]
pub fn compare(a: &str, b: &str) -> Ordering {
    let (va, vb) = (plain(a), plain(b));
    let (Some(na), Some(nb)) = (numbers(va), numbers(vb)) else {
        return compare_loosely(va, vb);
    };
    for i in 0..na.len().max(nb.len()) {
        let order = number(&na, i).cmp(&number(&nb, i));
        if order != Ordering::Equal {
            return order;
        }
    }
    let (Some((_, pa)), Some((_, pb))) = (va.split_once('-'), vb.split_once('-')) else {
        // at most one of them is a pre-release
        return vb.contains('-').cmp(&va.contains('-'));
    };
    let parts = |p: &str| -> Vec<String> { p.split('.').filter(|s| !s.is_empty()).map(str::to_owned).collect() };
    let (pa, pb) = (parts(pa), parts(pb));
    for (x, y) in pa.iter().zip(&pb) {
        let order = match (x.parse::<u32>(), y.parse::<u32>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => x.cmp(y),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    pa.len().cmp(&pb.len())
}

/// "~1.11.2": 1.11.2 or a later 1.11.z; "^1.11.2": 1.11.2 or a later 1.y.z. `same` is how many numbers have to match.
fn same_line(version: &str, base: &str, same: usize) -> bool {
    let (have, want) = (numbers(version).unwrap_or_default(), numbers(base).unwrap_or_default());
    (0..same).all(|i| number(&have, i) == number(&want, i)) && compare(version, base) != Ordering::Less
}

/// Is this version in one range, like ">=1.2 <2" or "26.2.x"?
#[must_use]
pub fn in_range(version: &str, range: &str) -> bool {
    range.split_whitespace().all(|part| {
        // before looking for ".x": build metadata like "+mc.26.x" has them too
        let token = part.split('+').next().unwrap_or(part);
        if token == "*" || token.is_empty() {
            return true;
        }
        if let Some(base) = token.strip_prefix('~') {
            return same_line(version, base, 2);
        }
        if let Some(base) = token.strip_prefix('^') {
            return same_line(version, base, 1);
        }
        // "26.2.x": that release line
        if let Some(base) = [".x", ".X", ".*"].iter().find_map(|end| token.strip_suffix(end)) {
            let v = plain(version);
            return v == base || v.strip_prefix(base).is_some_and(|rest| rest.starts_with('.'));
        }
        let (op, base) = [">=", "<=", ">", "<", "="]
            .iter()
            .find_map(|op| token.strip_prefix(op).map(|base| (*op, base)))
            .unwrap_or(("=", token));
        let order = compare(version, base);
        match op {
            ">=" => order != Ordering::Less,
            "<=" => order != Ordering::Greater,
            ">" => order == Ordering::Greater,
            "<" => order == Ordering::Less,
            _ => order == Ordering::Equal,
        }
    })
}

/// Is it in what a mod asks for: a range, or a list of them of which one is enough?
#[must_use]
pub fn satisfies(version: &str, ranges: &Value) -> bool {
    match ranges {
        Value::Array(list) => list.iter().any(|r| in_range(version, r.as_str().unwrap_or_default())),
        other => in_range(version, other.as_str().unwrap_or_default()),
    }
}

/// Such ranges to read: "~1.2 or ~1.3"
#[must_use]
pub fn range_text(ranges: &Value) -> String {
    match ranges {
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" or "),
        other => other.as_str().unwrap_or_default().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ranges() {
        for (name, version, range, ok) in [
            ("any", "1.0", "*", true),
            ("exact", "1.21.11", ">=1.21.11 <=1.21.11", true),
            ("not 1.21.1", "1.21.1", ">=1.21.11 <=1.21.11", false),
            ("26.1.2 in", "26.1.2", ">=26.1 <=26.1.2", true),
            ("26.1.3 out", "26.1.3", ">=26.1 <=26.1.2", false),
            ("26.2.x line", "26.2.1", "26.2.x", true),
            ("26.2.x base", "26.2", "26.2.x", true),
            ("26.2.x other", "26.20", "26.2.x", false),
            ("tilde", "26.4.1", "~26.4", true),
            ("tilde other", "26.5", "~26.4", false),
            ("loader new", "0.20.1", ">=0.19.5", true),
            ("loader old", "0.18.4", ">=0.19.5", false),
            ("kotlin build metadata", "1.14.4+kotlin.2.5.0", ">=1.14.4+kotlin.2.5.0", true),
            ("kotlin older", "1.13.6+kotlin.2.2.21", ">=1.14.4+kotlin.2.5.0", false),
            ("modrinth v prefix", "v3.1.6", ">=3.1.5", true),
            ("tilde later patch", "1.11.3", "~1.11.2", true),
            ("tilde earlier patch", "1.11.1", "~1.11.2", false),
            ("tilde next minor", "1.12.1", "~1.11.2", false),
            ("caret later minor", "1.12.1", "^1.11.3", true),
            ("caret earlier", "1.11.2", "^1.11.3", false),
            ("caret next major", "2.0.0", "^1.11.3", false),
            ("two digit minor", "1.12.1", ">=1.9.0", true),
            ("star line", "26.2.1", "26.2.*", true),
            ("too old", "3.1.4", ">=3.1.5", false),
            ("beta library", "1.3.1+mc.26.x", ">=1.3.0", true),
            ("too old release", "1.2.10+mc.26.2", ">=1.3.0", false),
            ("x in build metadata", "1.3.1+mc.26.x", ">=1.3.0+mc.26.x", true),
            ("missing zero", "1.3", ">=1.3.0", true),
            ("pre-release isn't there yet", "1.3.0-beta.2", ">=1.3.0", false),
            ("pre-releases allowed", "1.3.0-beta.2", ">=1.3.0-", true),
            ("release after pre-releases", "1.3.0", ">=1.3.0-", true),
            ("tilde with pre-releases", "26.2", "~26.2-", true),
            ("pre-release numbers", "1.3.0-beta.10", ">=1.3.0-beta.9", true),
            ("not in the usual form", "mc26.2-0.10", ">=mc26.2-0.9", true),
        ] {
            assert_eq!(in_range(version, range), ok, "{name}");
        }
    }

    #[test]
    fn range_lists() {
        let either = json!(["<1.0", ">=1.12.0"]);
        assert!(satisfies("1.12.1", &either));
        assert!(!satisfies("1.11.2", &either));
        assert!(satisfies("1.11.2", &json!(">=1.11.2")));
        assert_eq!(range_text(&either), "<1.0 or >=1.12.0");
    }
}
