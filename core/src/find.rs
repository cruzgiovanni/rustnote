use std::ops::Range;

pub fn matches(text: impl Iterator<Item = char>, query: &str, limit: usize) -> Vec<Range<usize>> {
    let needle: Vec<char> = query.chars().map(fold).collect();
    if needle.is_empty() {
        return Vec::new();
    }
    let borders = borders(&needle);
    let mut matched = 0;
    text.map(fold)
        .enumerate()
        .filter_map(|(at, character)| {
            matched = matched_after(&needle, &borders, matched, character);
            (matched == needle.len()).then(|| {
                matched = 0;
                let end = at + 1;
                end - needle.len()..end
            })
        })
        .take(limit)
        .collect()
}

fn borders(needle: &[char]) -> Vec<usize> {
    let mut borders = vec![0];
    for &character in &needle[1..] {
        let shorter = borders[borders.len() - 1];
        borders.push(matched_after(needle, &borders, shorter, character));
    }
    borders
}

fn matched_after(needle: &[char], borders: &[usize], mut matched: usize, character: char) -> usize {
    while matched > 0 && needle[matched] != character {
        matched = borders[matched - 1];
    }
    matched + usize::from(needle[matched] == character)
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
    if character.is_ascii() {
        return character.to_ascii_lowercase();
    }
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => character,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::XorShift;

    fn naive_matches(text: &[char], query: &[char]) -> Vec<Range<usize>> {
        let same = |at: usize| {
            text[at..at + query.len()]
                .iter()
                .zip(query)
                .all(|(left, right)| fold(*left) == fold(*right))
        };
        let mut found = Vec::new();
        let mut at = 0;
        while at + query.len() <= text.len() {
            if same(at) {
                found.push(at..at + query.len());
                at += query.len();
            } else {
                at += 1;
            }
        }
        found
    }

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
    fn a_failed_attempt_does_not_hide_the_match_inside_it() {
        for (text, query, start) in [
            ("aaab", "aab", 1),
            ("ababac", "abac", 2),
            ("aabaabaaa", "aabaaa", 3),
        ] {
            let found = matches(text.chars(), query, 10);
            assert_eq!(
                found.first(),
                Some(&(start..text.len())),
                "{query} in {text}"
            );
        }
    }

    #[test]
    fn agrees_with_comparing_the_query_at_every_position() {
        let mut rng = XorShift::new(0xF17D);
        let letters = ['a', 'A', 'b', 'B', 'ç', 'Ç', '\n', 'İ'];
        for _ in 0..2_000 {
            let mut random =
                |len: usize| -> Vec<char> { (0..len).map(|_| *rng.pick(&letters)).collect() };
            let text = random(60);
            for query_len in 1..6 {
                let query = random(query_len);
                assert_eq!(
                    matches(text.iter().copied(), &String::from_iter(&query), usize::MAX),
                    naive_matches(&text, &query),
                    "{query:?} in {text:?}"
                );
            }
        }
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
