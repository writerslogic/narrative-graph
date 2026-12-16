//! A text gives the same result however many threads read it.

use narrative_graph::heuristic::{analyze_document_in, analyze_in};
use narrative_graph::{Context, Options, ResolvedMention};
use std::path::Path;

fn excerpt(book: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/corpus/{book}.txt"));
    let text = std::fs::read_to_string(path).unwrap();
    let dated = "\n\nOn 3 May 1851 the ship left Dover. Then she turned west. \
                 On 9 May 1851 the ship reached Cork. She was late, so the captain swore.\n\n";
    let paragraphs: Vec<_> = text.split("\n\n").skip(60).take(900).collect();
    // Dates and connectives in every stretch, so that some links cross from one range to the next.
    let stretches: Vec<_> = paragraphs.chunks(9).map(|p| p.join("\n\n")).collect();
    stretches.join(dated)
}

#[test]
fn every_number_of_threads_reads_the_same_document() {
    let options = Options::default();
    for book in ["98", "1342"] {
        let text = excerpt(book);
        assert!(text.len() > 100_000, "{book} {}", text.len());
        let at = text.find("the captain").unwrap();
        let captain = ResolvedMention {
            span: [at, at + "the captain".len()],
            name: "Darcy".to_string(),
            confidence: 0.9,
        };
        let context = Context::default().with_resolved_mentions(vec![captain]);
        let read = |threads| {
            let context = context.clone().with_threads(threads);
            let document = analyze_document_in(&text, &options, &context).unwrap();
            let analysis = analyze_in(&text, &options, &context).unwrap();
            assert!(!document.proposition_links.is_empty());
            format!("{document:#?}\n{analysis:#?}")
        };
        let alone = read(1);
        for threads in [2, 3, 200] {
            let shared = read(threads);
            let differs = alone.lines().zip(shared.lines()).position(|(a, b)| a != b);
            assert!(
                alone == shared,
                "{book} on {threads} threads, line {differs:?}"
            );
        }
    }
}
