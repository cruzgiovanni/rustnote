use rustnote_core::buffer::Buffer;
use rustnote_core::markdown::{Viewport, highlight_line, visible_lines};
use rustnote_core::math::MathSheet;
use rustnote_core::store::Store;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cmp;
use std::env;
use std::hint::black_box;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

struct CountingAllocator;

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);

fn record_growth(bytes: usize) {
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
}

fn record_shrink(bytes: usize) {
    LIVE_BYTES.fetch_sub(bytes, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            record_growth(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
        record_shrink(layout.size());
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let resized = unsafe { System.realloc(pointer, layout, new_size) };
        if !resized.is_null() {
            match new_size.cmp(&layout.size()) {
                cmp::Ordering::Greater => record_growth(new_size - layout.size()),
                cmp::Ordering::Less => record_shrink(layout.size() - new_size),
                cmp::Ordering::Equal => {}
            }
        }
        resized
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const KB: usize = 1024;
const MB: usize = 1024 * KB;
const VISIBLE_LINES: usize = 80;
const VISIBLE_COLUMNS: usize = 120;
const RNG_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

const PROSE: &str = "# Chapter\n\nA paragraph with **bold** and plain text to fill the line, with accents like ação and coração.\n\n## Section\n\nAnother plain line of text to take up space.\n\n### Detail\n\n- item one\n- item **two**\n\n";
const WIDE_TEXT: &str = "日本語のテキスト 😀🚀 emoji e acentuação çãõé ";

struct XorShift(u64);

impl XorShift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}

fn live_bytes() -> usize {
    LIVE_BYTES.load(Ordering::Relaxed)
}

fn reset_peak() {
    PEAK_BYTES.store(live_bytes(), Ordering::Relaxed);
}

fn peak_bytes() -> usize {
    PEAK_BYTES.load(Ordering::Relaxed)
}

fn size(bytes: usize) -> String {
    if bytes < MB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    }
}

fn ratio(bytes: usize, file_bytes: usize) -> f64 {
    bytes as f64 / file_bytes as f64
}

fn repeat_to(pattern: &str, target_bytes: usize) -> String {
    pattern.repeat(target_bytes.div_ceil(pattern.len()))
}

fn screen_at(first_line: usize, first_column: usize) -> Viewport {
    Viewport {
        first_line,
        first_column,
        max_lines: VISIBLE_LINES,
        max_chars: VISIBLE_LINES * VISIBLE_COLUMNS,
    }
}

fn time_each(rounds: usize, mut operation: impl FnMut()) -> Vec<Duration> {
    (0..rounds)
        .map(|_| {
            let started = Instant::now();
            operation();
            started.elapsed()
        })
        .collect()
}

fn timed<T>(operation: impl FnOnce() -> T) -> (T, Duration) {
    let started = Instant::now();
    let value = operation();
    (value, started.elapsed())
}

fn percentile(sorted: &[Duration], fraction: f64) -> Duration {
    sorted[((sorted.len() - 1) as f64 * fraction).round() as usize]
}

fn report(label: &str, mut samples: Vec<Duration>) {
    samples.sort_unstable();
    println!(
        "  {label:<44} p50 {:>9.1?}  p99 {:>9.1?}  max {:>9.1?}",
        percentile(&samples, 0.50),
        percentile(&samples, 0.99),
        samples[samples.len() - 1],
    );
}

fn line(label: &str, value: impl std::fmt::Display) {
    println!("  {label:<44} {value}");
}

fn section(title: &str) {
    println!();
    println!("{title}");
}

fn memory_by_note_size(max_mb: usize) {
    section("heap per note size, exact bytes");
    let sizes = [
        KB,
        16 * KB,
        256 * KB,
        MB,
        10 * MB,
        100 * MB,
        500 * MB,
        1024 * MB,
    ];
    for target in sizes.into_iter().filter(|&target| target <= max_mb * MB) {
        let text = repeat_to(PROSE, target);
        let file_bytes = text.len();
        let before = live_bytes();
        let (buffer, load) = timed(|| Buffer::from_text(&text));
        let used = live_bytes() - before;
        drop(text);
        line(
            &format!("note of {}", size(file_bytes)),
            format!(
                "heap {:>10}  ({:.3}x)  load {load:.1?}",
                size(used),
                ratio(used, file_bytes)
            ),
        );
        drop(buffer);
    }
}

fn edit_churn(size_mb: usize, edits: usize) {
    section(&format!(
        "{edits} random edits spread over a {size_mb} MB note"
    ));
    let mut rng = XorShift(RNG_SEED);
    let text = repeat_to(PROSE, size_mb * MB);
    let file_bytes = text.len();
    let before_load = live_bytes();
    let mut buffer = Buffer::from_text(&text);
    let loaded = live_bytes() - before_load;
    drop(text);
    let baseline = live_bytes() - loaded;

    report(
        "insert 3 chars at a random spot",
        time_each(edits / 2, || {
            let at = rng.below(buffer.len_chars());
            buffer.insert(at, "xyz");
        }),
    );
    report(
        "remove 3 chars at a random spot",
        time_each(edits / 2, || {
            let at = rng.below(buffer.len_chars().saturating_sub(3));
            buffer.remove(at..at + 3);
        }),
    );
    let churned = live_bytes() - baseline;
    let flagged = buffer.needs_compaction();
    reset_peak();
    let (_, compaction) = timed(|| buffer.compact());
    let compaction_peak = peak_bytes() - baseline;
    let compacted = live_bytes() - baseline;
    for (label, bytes) in [
        ("heap after load", loaded),
        ("heap after the edits", churned),
        ("heap after compact()", compacted),
    ] {
        line(
            label,
            format!("{:>10}  ({:.2}x)", size(bytes), ratio(bytes, file_bytes)),
        );
    }
    line(
        "compact()",
        format!(
            "flagged {flagged}, took {compaction:.1?}, peak {}",
            size(compaction_peak)
        ),
    );
}

fn typing_session(size_mb: usize, keystrokes: usize) {
    section(&format!(
        "typing {keystrokes} chars in the middle of a {size_mb} MB note"
    ));
    let mut buffer = Buffer::from_text(&repeat_to(PROSE, size_mb * MB));
    let mut cursor = buffer.len_chars() / 2;
    let mut rng = XorShift(RNG_SEED);
    report(
        "keystroke + find cursor line + repaint",
        time_each(keystrokes, || {
            let key = if rng.below(12) == 0 { "\n" } else { "a" };
            buffer.insert(cursor, key);
            cursor += 1;
            let first = buffer
                .char_to_line(cursor)
                .saturating_sub(VISIBLE_LINES / 2);
            black_box(visible_lines(&buffer, screen_at(first, 0)));
        }),
    );
}

fn scrolling(size_mb: usize) {
    section(&format!("scrolling a {size_mb} MB note"));
    let buffer = Buffer::from_text(&repeat_to(PROSE, size_mb * MB));
    let mut rng = XorShift(RNG_SEED);
    let last = buffer.len_lines().saturating_sub(VISIBLE_LINES);
    report(
        "jump anywhere + repaint",
        time_each(5_000, || {
            black_box(visible_lines(&buffer, screen_at(rng.below(last), 0)));
        }),
    );
    let mut first = 0;
    report(
        "scroll 3 lines + repaint",
        time_each(5_000, || {
            first = (first + 3) % last;
            black_box(visible_lines(&buffer, screen_at(first, 0)));
        }),
    );
}

fn unicode_note(size_mb: usize) {
    section(&format!("{size_mb} MB of CJK, emoji and accents"));
    let text = repeat_to(&format!("{WIDE_TEXT}\n"), size_mb * MB);
    let file_bytes = text.len();
    let before = live_bytes();
    let (mut buffer, load) = timed(|| Buffer::from_text(&text));
    let used = live_bytes() - before;
    drop(text);
    let mut rng = XorShift(RNG_SEED);
    line(
        "load",
        format!(
            "{load:.1?}  heap {} ({:.3}x)",
            size(used),
            ratio(used, file_bytes)
        ),
    );
    report(
        "insert an emoji at a random char",
        time_each(20_000, || {
            let at = rng.below(buffer.len_chars());
            buffer.insert(at, "🦀");
        }),
    );
}

fn pathological_lines() {
    section("pathological lines");
    for size_mb in [1, 10, 50] {
        let buffer = Buffer::from_text(&repeat_to("plain text without breaks ", size_mb * MB));
        let width = buffer.len_chars();
        let mut rng = XorShift(RNG_SEED);
        report(
            &format!("single {size_mb} MB line, repaint at any column"),
            time_each(2_000, || {
                black_box(visible_lines(&buffer, screen_at(0, rng.below(width))));
            }),
        );
    }
    for openers in [1_000, 20_000, 200_000, 2_000_000] {
        let text = "**a ".repeat(openers);
        let mut spans = Vec::new();
        let (_, elapsed) = timed(|| highlight_line(&text, &mut spans));
        line(
            &format!("{openers} unclosed ** on one line ({})", size(text.len())),
            format!("{elapsed:.1?}"),
        );
    }
}

fn math_note(pairs: usize) -> Buffer {
    let mut note = String::from("/math\nprice = 12.5\n");
    for index in 0..pairs {
        note.push_str(&format!("price * {index} + 3 =\n{index} km to m =\n"));
    }
    Buffer::from_text(&note)
}

fn math_editing() {
    section("/math notes");
    let cancel = AtomicBool::new(false);
    for pairs in [50, 500, 5_000] {
        let mut buffer = math_note(pairs);
        let lines = buffer.len_lines();
        let mut sheet = MathSheet::new();
        let (_, first) = timed(|| sheet.update(&buffer, &cancel));
        let solved = sheet.results().iter().flatten().count();
        line(
            &format!("{lines} lines, first evaluation"),
            format!("{first:.1?}  ({solved} results)"),
        );

        let end_of_note = buffer.len_chars();
        buffer.insert(end_of_note, "1 + 1");
        let (_, at_end) = timed(|| sheet.update(&buffer, &cancel));
        line(
            &format!("{lines} lines, typing on the last line"),
            format!("{at_end:.1?}"),
        );

        let end_of_price = buffer.line_to_char(2) - 1;
        buffer.insert(end_of_price, "5");
        let (_, at_top) = timed(|| sheet.update(&buffer, &cancel));
        line(
            &format!("{lines} lines, changing price at the top"),
            format!("{at_top:.1?}"),
        );
    }
}

fn runaway_math() {
    section("/math runaway lines");
    let cancel = AtomicBool::new(false);
    for count in [1, 10, 40] {
        let mut buffer = Buffer::from_text(&format!("/math\n{}", "3^30000000\n".repeat(count)));
        let mut sheet = MathSheet::new();
        reset_peak();
        let before = live_bytes();
        let (_, first) = timed(|| sheet.update(&buffer, &cancel));
        let peak = peak_bytes() - before;
        let end_of_note = buffer.len_chars();
        buffer.insert(end_of_note, "2 + 2");
        let (_, again) = timed(|| sheet.update(&buffer, &cancel));
        line(
            &format!("{count} identical runaway lines"),
            format!(
                "first {first:.1?}, next keystroke {again:.1?}, peak heap +{}",
                size(peak)
            ),
        );
    }

    let buffer = Buffer::from_text(&format!(
        "/math\n{}",
        (3..43)
            .map(|base| format!("{base}^30000000\n"))
            .collect::<String>()
    ));
    let mut sheet = MathSheet::new();
    let (_, first) = timed(|| sheet.update(&buffer, &cancel));
    line("40 different runaway lines, first", format!("{first:.1?}"));

    let cancel = Arc::new(AtomicBool::new(false));
    let trigger = Arc::clone(&cancel);
    let canceller = thread::spawn(move || {
        thread::sleep(Duration::from_millis(10));
        trigger.store(true, Ordering::Relaxed);
        Instant::now()
    });
    let mut sheet = MathSheet::new();
    let outcome = sheet.update(&buffer, &cancel);
    let returned = Instant::now();
    let requested = canceller.join().expect("canceller thread");
    line(
        "cancel in the middle of those 40 lines",
        format!(
            "{outcome:?}, returned {:.1?} after the request",
            returned.saturating_duration_since(requested)
        ),
    );
}

fn many_notes(count: usize) -> io::Result<()> {
    section(&format!("{count} notes on disk"));
    let root = env::temp_dir().join(format!("rustnote-stress-{}", std::process::id()));
    let store = Store::open(&root)?;
    let (created, create) = timed(|| -> io::Result<()> {
        for index in 0..count {
            let id = store.create()?;
            store.write(&id, &format!("# Note {index}\n{PROSE}"))?;
        }
        Ok(())
    });
    created?;
    let before = live_bytes();
    let (notes, list) = timed(|| store.list());
    let notes = notes?;
    line(
        "create + write every note with fsync",
        format!("{create:.1?}"),
    );
    line(
        "list every note with its title",
        format!("{list:.1?}  heap {}", size(live_bytes() - before)),
    );
    drop(notes);

    let big = Buffer::from_text(&repeat_to(PROSE, 50 * MB));
    let id = store.create()?;
    let before = live_bytes();
    reset_peak();
    let (saved, save) = timed(|| store.write_with(&id, |writer| big.write_to(writer)));
    saved?;
    line(
        "save a 50 MB note with fsync",
        format!("{save:.1?}  peak heap +{}", size(peak_bytes() - before)),
    );
    std::fs::remove_dir_all(&root)
}

fn main() -> io::Result<()> {
    let max_mb = env::args()
        .nth(1)
        .and_then(|argument| argument.parse().ok())
        .unwrap_or(500);
    println!("heap before anything: {}", size(live_bytes()));
    memory_by_note_size(max_mb);
    edit_churn(50, 1_000_000);
    typing_session(50, 100_000);
    scrolling(50);
    unicode_note(20);
    pathological_lines();
    math_editing();
    runaway_math();
    many_notes(10_000)
}
