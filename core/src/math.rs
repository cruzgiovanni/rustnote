use crate::buffer::Buffer;
use crate::commands::NoteCommand;
use crate::markdown::{Kind, Span};
use fend_core::{Context, Interrupt};
use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const RESULT_MARKER: char = '=';

const ASSIGNMENT_MARKERS: [char; 2] = ['=', ':'];

const LINE_TIMEOUT: Duration = Duration::from_millis(50);
const UNTIMED_STEPS: u32 = 2_000;
const CHECKPOINT_INTERVAL: usize = 64;
const OPERATORS: &[u8] = b"+*/^=%";

#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Cancelled,
}

#[derive(Default)]
pub struct MathSheet {
    fingerprints: Vec<u64>,
    results: Vec<Option<String>>,
    checkpoints: Vec<Context>,
    timed_out: HashSet<u64>,
    variables: HashSet<String>,
}

impl MathSheet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn results(&self) -> &[Option<String>] {
        &self.results
    }

    pub fn result(&self, line: usize) -> Option<&str> {
        self.results.get(line)?.as_deref()
    }

    pub fn variables(&self) -> &HashSet<String> {
        &self.variables
    }

    pub fn update(&mut self, buffer: &Buffer, cancel: &AtomicBool) -> Outcome {
        if NoteCommand::of(buffer) != Some(NoteCommand::Math) {
            *self = Self::default();
            return Outcome::Complete;
        }
        let lines: Vec<String> = (0..buffer.len_lines())
            .filter_map(|index| buffer.line_string(index))
            .collect();
        let fingerprints: Vec<u64> = lines.iter().map(|line| fingerprint(line)).collect();
        if fingerprints == self.fingerprints {
            return Outcome::Complete;
        }
        self.variables = lines
            .iter()
            .skip(1)
            .filter_map(|line| assignment(request(line.trim()).0))
            .map(|(name, _)| name.to_owned())
            .collect();
        let start = self.rewind(first_difference(&self.fingerprints, &fingerprints));
        let mut context = self.checkpoints[self.checkpoints.len() - 1].clone();
        for (index, line) in lines.iter().enumerate().skip(start) {
            if index % CHECKPOINT_INTERVAL == 0
                && index / CHECKPOINT_INTERVAL == self.checkpoints.len()
            {
                self.checkpoints.push(context.clone());
            }
            let result = match index {
                0 => None,
                _ => match self.evaluate(line, fingerprints[index], &mut context, cancel) {
                    LineOutcome::Done(result) => result,
                    LineOutcome::Cancelled => return Outcome::Cancelled,
                },
            };
            self.results.push(result);
            self.fingerprints.push(fingerprints[index]);
        }
        Outcome::Complete
    }

    fn rewind(&mut self, first_changed_line: usize) -> usize {
        if self.checkpoints.is_empty() {
            self.checkpoints.push(Context::new());
        }
        let block = (first_changed_line / CHECKPOINT_INTERVAL).min(self.checkpoints.len() - 1);
        let start = block * CHECKPOINT_INTERVAL;
        self.checkpoints.truncate(block + 1);
        self.results.truncate(start);
        self.fingerprints.truncate(start);
        start
    }

    fn evaluate(
        &mut self,
        line: &str,
        fingerprint: u64,
        context: &mut Context,
        cancel: &AtomicBool,
    ) -> LineOutcome {
        let (expression, asks_for_result) = request(line.trim());
        let worth_evaluating = asks_for_result || looks_like_math(expression);
        if expression.is_empty() || !worth_evaluating || self.timed_out.contains(&fingerprint) {
            return LineOutcome::Done(None);
        }
        let expression = match assignment(expression) {
            Some((name, value)) => Cow::Owned(format!("{name} = {value}")),
            None => Cow::Borrowed(expression),
        };
        let interruption = Interruption::new(cancel);
        match fend_core::evaluate_with_interrupt(&expression, context, &interruption) {
            Ok(result) => LineOutcome::Done(
                asks_for_result
                    .then(|| displayable(result.get_main_result()))
                    .flatten(),
            ),
            Err(_) if interruption.cancelled() => LineOutcome::Cancelled,
            Err(_) => {
                if interruption.expired() {
                    self.timed_out.insert(fingerprint);
                }
                LineOutcome::Done(None)
            }
        }
    }
}

enum LineOutcome {
    Done(Option<String>),
    Cancelled,
}

struct Interruption<'a> {
    deadline: Instant,
    steps: AtomicU32,
    cancel: &'a AtomicBool,
}

impl<'a> Interruption<'a> {
    fn new(cancel: &'a AtomicBool) -> Self {
        Self {
            deadline: Instant::now() + LINE_TIMEOUT,
            steps: AtomicU32::new(0),
            cancel,
        }
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn expired(&self) -> bool {
        self.steps.load(Ordering::Relaxed) > UNTIMED_STEPS && Instant::now() >= self.deadline
    }
}

impl Interrupt for Interruption<'_> {
    fn should_interrupt(&self) -> bool {
        self.steps.fetch_add(1, Ordering::Relaxed);
        self.cancelled() || self.expired()
    }
}

pub fn highlight(text: &str, variables: &HashSet<String>) -> Vec<Span> {
    let mut out = Vec::new();
    let mut text_start = 0;
    for (start, name) in identifiers(text) {
        if variables.contains(name) {
            let end = start + name.len();
            push_span(&mut out, text_start, start, Kind::Text);
            push_span(&mut out, start, end, Kind::Variable);
            text_start = end;
        }
    }
    push_span(&mut out, text_start, text.len(), Kind::Text);
    out
}

fn push_span(out: &mut Vec<Span>, start: usize, end: usize, kind: Kind) {
    if start < end {
        out.push(Span { start, end, kind });
    }
}

fn request(input: &str) -> (&str, bool) {
    match input.strip_suffix(RESULT_MARKER) {
        Some(expression) => (expression.trim_end(), true),
        None => (input, false),
    }
}

fn assignment(expression: &str) -> Option<(&str, &str)> {
    let (start, name) = identifiers(expression).next()?;
    if start != 0 {
        return None;
    }
    let value = expression[name.len()..]
        .trim_start()
        .strip_prefix(ASSIGNMENT_MARKERS)?
        .trim_start();
    let is_value = !value.is_empty() && !value.starts_with(RESULT_MARKER);
    is_value.then_some((name, value))
}

fn identifiers(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let is_word = |character: char| character.is_alphanumeric() || character == '_';
    let mut chars = text.char_indices().peekable();
    let mut previous_is_word = false;
    std::iter::from_fn(move || {
        while let Some((start, character)) = chars.next() {
            let starts_name = !previous_is_word && (character.is_alphabetic() || character == '_');
            previous_is_word = is_word(character);
            if !starts_name {
                continue;
            }
            let mut end = start + character.len_utf8();
            while let Some(&(at, next)) = chars.peek().filter(|&&(_, next)| is_word(next)) {
                end = at + next.len_utf8();
                chars.next();
            }
            return Some((start, &text[start..end]));
        }
        None
    })
}

fn looks_like_math(input: &str) -> bool {
    input
        .bytes()
        .any(|byte| byte.is_ascii_digit() || OPERATORS.contains(&byte))
}

fn displayable(output: &str) -> Option<String> {
    let output = output.trim();
    (!output.is_empty()).then(|| output.to_owned())
}

fn fingerprint(line: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    line.hash(&mut hasher);
    hasher.finish()
}

fn first_difference(old: &[u64], new: &[u64]) -> usize {
    old.iter()
        .zip(new)
        .position(|(previous, current)| previous != current)
        .unwrap_or(old.len().min(new.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::XorShift;
    use std::sync::Arc;
    use std::thread;

    fn evaluate(text: &str) -> Vec<Option<String>> {
        let mut sheet = MathSheet::new();
        assert_eq!(
            sheet.update(&Buffer::from_text(text), &AtomicBool::new(false)),
            Outcome::Complete
        );
        sheet.results().to_vec()
    }

    fn some(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    #[test]
    fn simple_calculations() {
        assert_eq!(
            evaluate("/math\n1 + 1 =\n2 * 3="),
            vec![None, some("2"), some("6")]
        );
    }

    #[test]
    fn results_only_follow_an_equals_sign() {
        assert_eq!(
            evaluate("/math\n1 + 1\n2 * 3 =\n5 ="),
            vec![None, None, some("6"), some("5")]
        );
    }

    #[test]
    fn variables_carry_over_to_following_lines() {
        assert_eq!(
            evaluate("/math\nbanana = 5\napple = 3\nbanana + apple =\nbanana ="),
            vec![None, None, None, some("8"), some("5")]
        );
    }

    #[test]
    fn variables_can_be_assigned_with_a_colon() {
        assert_eq!(
            evaluate("/math\nbanana: 5\napple : 3\nbanana + apple =\ntotal: banana * 2 ="),
            vec![None, None, None, some("8"), some("10")]
        );
    }

    #[test]
    fn assigned_names_are_tracked() {
        let mut sheet = MathSheet::new();
        let text = "/math\nbanana = 5\napple: 3\nbanana + apple =\nbanana =\nnotes";
        let _ = sheet.update(&Buffer::from_text(text), &AtomicBool::new(false));
        let mut names: Vec<&str> = sheet.variables().iter().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["apple", "banana"]);
    }

    #[test]
    fn highlighting_marks_the_variables() {
        let variables: HashSet<String> = ["banana".to_owned(), "maçã".to_owned()].into();
        let text = "banana + maçã + bananas =";
        let kinds: Vec<(Kind, &str)> = highlight(text, &variables)
            .iter()
            .map(|span| (span.kind, &text[span.start..span.end]))
            .collect();
        assert_eq!(
            kinds,
            [
                (Kind::Variable, "banana"),
                (Kind::Text, " + "),
                (Kind::Variable, "maçã"),
                (Kind::Text, " + bananas ="),
            ]
        );
    }

    #[test]
    fn unit_conversion() {
        let output = evaluate("/math\n10 km to miles =")[1]
            .clone()
            .expect("should convert");
        assert!(output.contains("6.2137"), "unexpected output: {output}");
        assert!(output.ends_with("miles"), "unexpected output: {output}");
    }

    #[test]
    fn plain_text_gets_no_result() {
        assert_eq!(evaluate("/math\ngrocery list\nm\n42\n"), vec![None; 5]);
    }

    #[test]
    fn invalid_line_has_no_result() {
        assert_eq!(
            evaluate("/math\n1 + =\n2 + 2 =\n="),
            vec![None, None, some("4"), None]
        );
    }

    #[test]
    fn non_math_notes_are_not_evaluated() {
        assert!(evaluate("1 + 1\n2 + 2").is_empty());
    }

    #[test]
    fn removing_the_command_clears_results() {
        let mut sheet = MathSheet::new();
        let cancel = AtomicBool::new(false);
        let _ = sheet.update(&Buffer::from_text("/math\n1 + 1 ="), &cancel);
        let _ = sheet.update(&Buffer::from_text("math\n1 + 1 ="), &cancel);
        assert!(sheet.results().is_empty());
    }

    #[test]
    fn variables_survive_checkpoints() {
        let mut lines = vec!["/math".to_owned(), "rate = 3".to_owned()];
        lines.extend((2..300).map(|index| format!("rate * {index} =")));
        let mut buffer = Buffer::from_text(&lines.join("\n"));
        let mut sheet = MathSheet::new();
        let cancel = AtomicBool::new(false);
        let _ = sheet.update(&buffer, &cancel);
        assert_eq!(sheet.result(299), Some("897"));

        let end_of_number = buffer.line_to_char(201) - 3;
        buffer.insert(end_of_number, "0");
        let _ = sheet.update(&buffer, &cancel);
        assert_eq!(sheet.result(200), Some("6000"));
        assert_eq!(sheet.result(299), Some("897"));
    }

    #[test]
    fn incremental_updates_match_a_fresh_evaluation() {
        let edits = [
            "x = 2",
            "x * 4 =",
            "y = x + 1",
            "y ^ 2 =",
            "1 + =",
            "notes",
            "3 km to m =",
            "x =",
            "",
        ];
        let mut rng = XorShift::new(9);
        let mut lines: Vec<String> = vec!["/math".to_owned()];
        lines.extend((0..150).map(|_| rng.pick(&edits).to_string()));
        let mut sheet = MathSheet::new();
        let cancel = AtomicBool::new(false);
        for _ in 0..60 {
            let target = 1 + rng.below(lines.len() - 1);
            lines[target] = rng.pick(&edits).to_string();
            let text = lines.join("\n");
            let _ = sheet.update(&Buffer::from_text(&text), &cancel);
            assert_eq!(sheet.results(), evaluate(&text).as_slice());
        }
    }

    #[test]
    fn runaway_line_is_cut_off_and_remembered() {
        let buffer = Buffer::from_text("/math\n3^30000000 =\n1 + 1 =");
        let mut sheet = MathSheet::new();
        let cancel = AtomicBool::new(false);
        let started = Instant::now();
        let _ = sheet.update(&buffer, &cancel);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(sheet.results(), [None, None, some("2")]);

        let mut edited = buffer.clone();
        let quickest = (0..5)
            .map(|_| {
                edited.insert(edited.len_chars() - 2, "0");
                let started = Instant::now();
                let _ = sheet.update(&edited, &cancel);
                started.elapsed()
            })
            .min();
        assert!(quickest < Some(LINE_TIMEOUT));
        assert_eq!(sheet.result(2), Some("100001"));
    }

    #[test]
    fn a_stalled_computer_does_not_cut_off_simple_lines() {
        let cancel = AtomicBool::new(false);
        let past_deadline = |line: &str| {
            let interruption = Interruption {
                deadline: Instant::now(),
                ..Interruption::new(&cancel)
            };
            fend_core::evaluate_with_interrupt(line, &mut Context::new(), &interruption)
                .map(|result| result.get_main_result().to_owned())
                .map_err(|_| interruption.expired())
        };
        assert_eq!(past_deadline("3 km to m"), Ok("3000 m".to_owned()));
        assert_eq!(past_deadline("1 + "), Err(false));
        assert_eq!(past_deadline("3^30000000"), Err(true));
    }

    #[test]
    fn cancellation_stops_promptly_and_resumes_correctly() {
        let mut text = String::from("/math\n");
        text.push_str(
            &(3..13)
                .map(|base| format!("{base}^30000000 =\n"))
                .collect::<String>(),
        );
        text.push_str("2 + 2 =");
        let buffer = Buffer::from_text(&text);
        let cancel = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancel);
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            trigger.store(true, Ordering::Relaxed);
        });
        let mut sheet = MathSheet::new();
        let started = Instant::now();
        assert_eq!(sheet.update(&buffer, &cancel), Outcome::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(5));
        canceller.join().unwrap();

        cancel.store(false, Ordering::Relaxed);
        assert_eq!(sheet.update(&buffer, &cancel), Outcome::Complete);
        assert_eq!(sheet.results().last().cloned().flatten(), some("4"));
        assert_eq!(sheet.results().len(), buffer.len_lines());
    }
}
