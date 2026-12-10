//! "Did you mean" suggestions for misspelled keys and enum members.

// ========================================================================
// Constants
// ========================================================================

/// A candidate is suggested only within this fraction of the name's length
/// in edits, and always within at least one edit.
const MAX_EDIT_FRACTION: usize = 3;

// ========================================================================
// Suggestions
// ========================================================================

/// The candidate closest to `name` by edit distance, if any is close enough.
pub(crate) fn closest<'a>(
    name: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let limit = (name.chars().count() / MAX_EDIT_FRACTION).max(1);
    candidates
        .into_iter()
        .map(|candidate| (edit_distance(name, candidate), candidate))
        .filter(|(distance, _)| *distance <= limit)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// Edit distance counting insertions, deletions, substitutions, and swaps of
/// two adjacent characters, the most common typo, as one edit each.
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in table.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in table[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (table[i - 1][j] + 1)
                .min(table[i][j - 1] + 1)
                .min(table[i - 1][j - 1] + cost);
            let is_swap = i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1];
            if is_swap {
                best = best.min(table[i - 2][j - 2] + 1);
            }
            table[i][j] = best;
        }
    }
    table[a.len()][b.len()]
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_closest_suggests_only_near_names() {
        let fields = ["timeout", "port", "tls"];
        assert_eq!(closest("timeot", fields), Some("timeout"));
        assert_eq!(closest("prot", fields), Some("port"));
        assert_eq!(closest("certificate", fields), None);
        assert_eq!(closest("x", ["y"]), Some("y"));
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
