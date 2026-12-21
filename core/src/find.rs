use std::ops::Range;

pub fn matches(
    text: impl Iterator<Item = char> + Clone,
    query: &str,
    limit: usize,
) -> Vec<Range<usize>> {
    let needle: Vec<char> = query.chars().map(fold).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut rest = text;
    let mut at = 0;
    while found.len() < limit {
        let candidate = rest.clone().map(fold).take(needle.len());
        if candidate.eq(needle.iter().copied()) {
            found.push(at..at + needle.len());
            at += needle.len();
            rest.nth(needle.len() - 1);
        } else if rest.next().is_some() {
            at += 1;
        } else {
            break;
        }
    }
    found
}

pub fn next_after(found: &[Range<usize>], at: usize) -> Option<usize> {
    match found.iter().position(|range| range.start >= at) {
        Some(index) => Some(index),
        None => (!found.is_empty()).then_some(0),
    }
}

pub fn previous_before(found: &[Range<usize>], at: usize) -> Option<usize> {
    match found.iter().rposition(|range| range.start < at) {
        Some(index) => Some(index),
        None => found.len().checked_sub(1),
    }
}

fn fold(character: char) -> char {
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => character,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_match_ignoring_case() {
        assert_eq!(
            matches("Pão, pão e PÃO".chars(), "pão", 10),
            [0..3, 5..8, 11..14]
        );
        assert_eq!(matches("aaaa".chars(), "aa", 10), [0..2, 2..4]);
        assert_eq!(matches("abc".chars(), "", 10), []);
        assert_eq!(matches("abc".chars(), "abcd", 10), []);
        assert_eq!(matches("xabab".chars(), "ab", 10), [1..3, 3..5]);
    }

    #[test]
    fn stops_at_the_limit() {
        assert_eq!(matches("a".repeat(100).chars(), "a", 3).len(), 3);
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let found = [2..4, 8..10];
        assert_eq!(next_after(&found, 0), Some(0));
        assert_eq!(next_after(&found, 3), Some(1));
        assert_eq!(next_after(&found, 9), Some(0));
        assert_eq!(previous_before(&found, 9), Some(1));
        assert_eq!(previous_before(&found, 2), Some(1));
        assert_eq!(next_after(&[], 0), None);
        assert_eq!(previous_before(&[], 0), None);
    }
}
