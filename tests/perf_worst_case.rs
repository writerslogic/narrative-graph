//! Wall-clock checks on constructed worst cases. Ignored by default; run with
//! `cargo test --release --test perf_worst_case -- --ignored --nocapture`.
use narrative_graph::{analyze_document, Options};
use std::time::{Duration, Instant};

fn time_document(label: &str, text: &str, bound: Duration) {
    let started = Instant::now();
    let document = analyze_document(text, &Options::default()).expect("analysis failed");
    let elapsed = started.elapsed();
    eprintln!(
        "{label}: {} bytes, {} mentions, {elapsed:?}",
        text.len(),
        document.mentions.len()
    );
    assert!(elapsed < bound, "{label} took {elapsed:?}");
}

#[test]
#[ignore]
fn many_quotations_without_a_sentence_terminator() {
    let text = "\"go now\" ".repeat(60_000);
    time_document("quotes", &text, Duration::from_secs(60));
}
