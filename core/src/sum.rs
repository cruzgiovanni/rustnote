use crate::markdown::heading_text;
use std::ops::Range;

const DECIMAL_COMMA: char = ',';
const DECIMAL_POINT: char = '.';
const GROUP_LEN: usize = 3;
const MAX_DIGITS: usize = 18;
const MINUS_SIGNS: [char; 2] = ['-', '−'];
const CURRENCIES: [&str; 4] = ["R$", "$", "€", "£"];
const JOINERS: [char; 3] = ['/', ':', '-'];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amount {
    pub bytes: Range<usize>,
    value: i128,
    decimals: u32,
    separator: Option<char>,
}

pub fn total(lines: impl Iterator<Item = String>) -> Option<String> {
    let amounts: Vec<Amount> = lines.filter_map(|line| amount(&line)).collect();
    let decimals = amounts.iter().map(|amount| amount.decimals).max()?;
    let sum = amounts.iter().try_fold(0_i128, |sum, amount| {
        let scale = 10_i128.checked_pow(decimals - amount.decimals)?;
        sum.checked_add(amount.value.checked_mul(scale)?)
    })?;
    let separator = match amounts
        .iter()
        .any(|amount| amount.separator == Some(DECIMAL_COMMA))
    {
        true => DECIMAL_COMMA,
        false => DECIMAL_POINT,
    };
    Some(formatted(sum, decimals as usize, separator))
}

pub fn amount(line: &str) -> Option<Amount> {
    if heading_text(line).is_some() {
        return None;
    }
    number_ranges(line)
        .into_iter()
        .rev()
        .find_map(|bytes| parse(line, bytes))
}

fn number_ranges(line: &str) -> Vec<Range<usize>> {
    let bytes = line.as_bytes();
    let is_digit = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_digit);
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !is_digit(at) {
            at += 1;
            continue;
        }
        let start = at;
        while is_digit(at) || (matches!(bytes.get(at), Some(b'.' | b',')) && is_digit(at + 1)) {
            at += 1;
        }
        ranges.push(start..at);
    }
    ranges
}

fn parse(line: &str, bytes: Range<usize>) -> Option<Amount> {
    let (before, after) = (&line[..bytes.start], &line[bytes.end..]);
    let continues_word = before
        .chars()
        .next_back()
        .is_some_and(|previous| previous.is_alphanumeric() || previous == '_');
    let digits_before = before
        .strip_suffix(JOINERS)
        .is_some_and(|rest| rest.ends_with(|last: char| last.is_ascii_digit()));
    let digits_after = after
        .strip_prefix(JOINERS)
        .is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_digit()));
    if continues_word || digits_before || digits_after || after.starts_with('%') {
        return None;
    }
    let number = &line[bytes.clone()];
    let separator = decimal_separator(number);
    let decimals = separator.map_or(0, |at| number.len() - at - 1);
    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
    if digits.len() > MAX_DIGITS {
        return None;
    }
    let value: i128 = digits.parse().ok()?;
    Some(Amount {
        value: if is_negative(before) { -value } else { value },
        decimals: decimals as u32,
        separator: separator.and_then(|at| number[at..].chars().next()),
        bytes,
    })
}

fn decimal_separator(number: &str) -> Option<usize> {
    let last = number.rfind([DECIMAL_COMMA, DECIMAL_POINT])?;
    let kind = &number[last..=last];
    if number.matches(kind).count() > 1 {
        return None;
    }
    let whole = &number[..last];
    let is_only_separator = !whole.contains([DECIMAL_COMMA, DECIMAL_POINT]);
    let looks_grouped =
        number.len() - last - 1 == GROUP_LEN && whole.len() <= GROUP_LEN && !whole.starts_with('0');
    (!(is_only_separator && looks_grouped)).then_some(last)
}

fn is_negative(before: &str) -> bool {
    let before = CURRENCIES
        .iter()
        .find_map(|currency| before.trim_end().strip_suffix(currency))
        .unwrap_or(before);
    before
        .strip_suffix(MINUS_SIGNS)
        .is_some_and(|rest| rest.is_empty() || rest.ends_with([' ', '\t', '(']))
}

fn formatted(value: i128, decimals: usize, separator: char) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let digits = format!("{:0>width$}", value.unsigned_abs(), width = decimals + 1);
    let (whole, fraction) = digits.split_at(digits.len() - decimals);
    match decimals {
        0 => format!("{sign}{whole}"),
        _ => format!("{sign}{whole}{separator}{fraction}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sum(text: &str) -> Option<String> {
        total(text.lines().map(str::to_owned))
    }

    fn counted(line: &str) -> Option<&str> {
        amount(line).map(|amount| &line[amount.bytes])
    }

    #[test]
    fn adds_one_number_from_each_line() {
        assert_eq!(sum("Jaime 43\nJohan 28").as_deref(), Some("71"));
        assert_eq!(sum("5 bananas\n☐ 2 leites\n☑ pão 6").as_deref(), Some("13"));
        assert_eq!(sum("sem número"), None);
        assert_eq!(sum(""), None);
    }

    #[test]
    fn the_last_number_of_the_line_counts() {
        assert_eq!(counted("2 cocas R$ 7,50"), Some("7,50"));
        assert_eq!(counted("H2O"), None);
        assert_eq!(counted("arroz 5kg"), Some("5"));
        assert_eq!(counted("# Dezembro 2026"), None);
    }

    #[test]
    fn dates_times_and_percentages_are_not_amounts() {
        assert_eq!(counted("luz 120 em 12/05/2026"), Some("120"));
        assert_eq!(counted("reunião 15:30"), None);
        assert_eq!(counted("2026-12-21"), None);
        assert_eq!(counted("desconto 10%"), None);
        assert_eq!(counted("diária 80/dia"), Some("80"));
    }

    #[test]
    fn understands_commas_points_and_thousands() {
        assert_eq!(sum("a 1.200,50\nb 0,5").as_deref(), Some("1201,00"));
        assert_eq!(sum("a 1,200.50\nb 0.5").as_deref(), Some("1201.00"));
        assert_eq!(sum("a 1.200\nb 1,200").as_deref(), Some("2400"));
        assert_eq!(sum("a 1.234.567").as_deref(), Some("1234567"));
        assert_eq!(sum("a 0.125\nb 12.5").as_deref(), Some("12.625"));
        assert_eq!(sum("a 0,1\nb 0,2").as_deref(), Some("0,3"));
    }

    #[test]
    fn a_minus_right_before_the_number_subtracts() {
        assert_eq!(sum("salário 100\naluguel -130").as_deref(), Some("-30"));
        assert_eq!(sum("vale 50\nmercado -R$ 20,05").as_deref(), Some("29,95"));
        assert_eq!(sum("- 20\n- 5").as_deref(), Some("25"));
        assert_eq!(sum("a -0,05").as_deref(), Some("-0,05"));
    }

    #[test]
    fn absurd_numbers_are_ignored_instead_of_overflowing() {
        let long = "9".repeat(MAX_DIGITS + 1);
        assert_eq!(sum(&format!("a {long}\nb 2")).as_deref(), Some("2"));
        let tiny = format!("a 0,{}1", "0".repeat(MAX_DIGITS - 2));
        let huge = "9".repeat(MAX_DIGITS);
        assert!(sum(&format!("{tiny}\nb {huge}")).is_some());
    }
}
