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

#[test]
#[ignore]
fn anaphoric_objects_in_one_unpunctuated_sentence() {
    for repeats in [5_000, 10_000, 20_000] {
        let text = "Mary took it and ".repeat(repeats);
        time_document("objects", &text, Duration::from_secs(120));
    }
}

fn invented_name(mut n: usize) -> String {
    let mut name = String::from("Q");
    for _ in 0..4 {
        name.push((b'a' + (n % 26) as u8) as char);
        n /= 26;
    }
    name
}

#[test]
#[ignore]
fn relation_candidates_in_one_unpunctuated_name_list() {
    for names in [5_000, 10_000, 20_000] {
        let list: Vec<_> = (0..names).map(invented_name).collect();
        let text = format!("The roster reads {}", list.join(", "));
        time_document("relations", &text, Duration::from_secs(120));
    }
}
