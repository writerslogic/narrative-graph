use narrative_graph::{
    analyze_document_in, extract_aggregates_in, ChapterInput, ChapterPosition, Context,
    DialogueLine, DocumentAnalysis, NarrativeGraphError, Options, ResolvedMention, ResolvedSpeaker,
    Series,
};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn mention(text: &str, words: &str, name: &str, confidence: f32) -> ResolvedMention {
    let start = text.find(words).unwrap();
    ResolvedMention {
        span: [start, start + words.len()],
        name: name.into(),
        confidence,
    }
}

fn read(text: &str, context: &Context) -> DocumentAnalysis {
    analyze_document_in(text, &Options::default(), context).unwrap()
}

fn triples(document: &DocumentAnalysis) -> Vec<[&str; 3]> {
    document
        .timeline
        .iter()
        .map(|f| {
            let c = &f.candidate;
            [c.subject.as_str(), c.relation.as_str(), c.object.as_str()]
        })
        .collect()
}

const UNRESOLVED: &str = "Nora met Elena. The old smuggler loved Victor.";

#[test]
fn a_supplied_mention_fills_a_gap_and_is_reported_as_supplied() {
    let alone = read(UNRESOLVED, &Context::default());
    assert!(!triples(&alone).contains(&["nora", "loves", "victor"]));

    let context = Context::default().with_resolved_mentions(vec![mention(
        UNRESOLVED,
        "The old smuggler",
        "Nora",
        0.8,
    )]);
    let document = read(UNRESOLVED, &context);
    let loves = document
        .timeline
        .iter()
        .find(|f| f.candidate.relation == "loves")
        .unwrap();
    assert_eq!(loves.candidate.subject, "nora");
    let evidence = loves.evidence.as_ref().unwrap();
    assert_eq!(evidence.subject.supplied, Some(0.8));
    assert_eq!(evidence.object.supplied, None);
    assert_eq!(loves.calibrated_confidence, None);
    assert!(
        extract_aggregates_in(UNRESOLVED, &Options::default(), &context)
            .unwrap()
            .iter()
            .any(|a| a.relation == "loves" && a.subject == "nora")
    );
}

#[test]
fn supplied_evidence_never_replaces_what_the_text_settles() {
    let text = "Nora loved Victor. Elena slept.";
    let plain = read(text, &Context::default());
    for context in [
        // The reader already resolved these words.
        mention(text, "Nora", "Elena", 1.0),
        // No such character.
        mention(text, "slept", "Marguerite", 1.0),
    ] {
        let document = read(
            text,
            &Context::default().with_resolved_mentions(vec![context]),
        );
        assert_eq!(triples(&document), triples(&plain));
        assert_eq!(document.mentions, plain.mentions);
    }
    let floor = Options {
        min_confidence: Some(0.5),
        ..Options::default()
    };
    let weak = Context::default().with_resolved_mentions(vec![mention(
        UNRESOLVED,
        "The old smuggler",
        "Nora",
        0.4,
    )]);
    let document = analyze_document_in(UNRESOLVED, &floor, &weak).unwrap();
    assert!(!triples(&document).contains(&["nora", "loves", "victor"]));
}

#[test]
fn a_supplied_speaker_fills_only_an_unattributed_line() {
    let text =
        "Nora and Elena met Victor by the gate.\n\n\"It is late.\"\n\n\"Go home,\" said Elena.";
    let speaker = |quote: &str, speaker: &str| {
        let start = text.find(quote).unwrap();
        ResolvedSpeaker {
            quote: [start, start + quote.len()],
            speaker: speaker.into(),
            confidence: 0.9,
        }
    };
    let plain = read(text, &Context::default());
    assert_eq!(plain.dialogue.lines[1].speaker.as_deref(), Some("elena"));
    let document = read(
        text,
        &Context::default().with_resolved_speakers(vec![
            speaker("It is late.", "Victor"),
            speaker("Go home,", "Victor"),
        ]),
    );
    let lines = &document.dialogue.lines;
    assert_eq!(lines[1].speaker.as_deref(), Some("elena"));
    assert!(!lines[1].supplied);
    // The text never says who speaks first, so the caller's answer stands before any turn-order guess.
    assert!(!plain.dialogue.lines[0].supplied);
    assert_eq!(lines[0].speaker.as_deref(), Some("victor"));
    let chance = |line: &DialogueLine| line.confidence.unwrap();
    assert!(chance(&lines[0]) > chance(&plain.dialogue.lines[0]));
    assert!(chance(&lines[0]) >= 0.85);
}

#[test]
fn malformed_evidence_is_an_error() {
    let text = "Éa slept.";
    let resolved = |span, confidence| {
        Context::default().with_resolved_mentions(vec![ResolvedMention {
            span,
            name: "Éa".into(),
            confidence,
        }])
    };
    let options = Options::default();
    for span in [[1, 3], [0, 0], [3, 2], [0, text.len() + 1]] {
        assert!(matches!(
            analyze_document_in(text, &options, &resolved(span, 0.5)),
            Err(NarrativeGraphError::InvalidEvidenceSpan(found)) if found == span
        ));
    }
    for confidence in [-0.1, 1.1, f32::NAN] {
        assert!(matches!(
            analyze_document_in(text, &options, &resolved([0, 3], confidence)),
            Err(NarrativeGraphError::InvalidEvidenceConfidence(_))
        ));
    }
    for confidence in [0.0, 1.0] {
        assert!(analyze_document_in(text, &options, &resolved([0, 3], confidence)).is_ok());
    }
}

#[test]
fn cancellation_stops_extraction() {
    let flag = Arc::new(AtomicBool::new(false));
    let context = Context::default().with_cancellation(flag.clone());
    let options = Options::default();
    assert!(analyze_document_in("Nora met Elena.", &options, &context).is_ok());
    flag.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(matches!(
        analyze_document_in("Nora met Elena.", &options, &context),
        Err(NarrativeGraphError::Cancelled)
    ));
    assert!(matches!(
        extract_aggregates_in("Nora met Elena.", &options, &context),
        Err(NarrativeGraphError::Cancelled)
    ));
}

const CHAPTERS: [&str; 4] = [
    "Nora loved Victor. Elena is Nora's friend.",
    "Victor hated Dev. Nora loved Victor.",
    "Dev mentors Elena.",
    "Elena married Dev.",
];

fn position(chapter: usize) -> ChapterPosition {
    ChapterPosition {
        book: 1,
        chapter: chapter as u32,
    }
}

fn refresh(series: &mut Series, texts: &[&str], workers: usize) -> narrative_graph::SeriesDelta {
    let context = Context::default();
    let inputs: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(i, text)| ChapterInput {
            position: position(i),
            text,
            context: &context,
        })
        .collect();
    series.refresh_all(&inputs, workers).unwrap()
}

#[test]
fn a_refresh_reads_only_what_changed_and_reports_the_difference() {
    let mut series = Series::new(Options::default());
    let first = refresh(&mut series, &CHAPTERS, 1);
    assert_eq!(first.read.len(), 4);
    assert_eq!(first.added.len(), series.aggregates().len());
    assert_eq!(
        refresh(&mut series, &CHAPTERS, 1),
        narrative_graph::SeriesDelta::default()
    );

    let before = series.aggregates();
    let mut edited = CHAPTERS;
    edited[1] = "Victor feared Dev. Nora loved Victor.";
    let delta = refresh(&mut series, &edited, 1);
    assert_eq!(delta.read, [position(1)]);
    assert!(delta.removed.iter().all(|a| a.relation == "hates"));
    assert_eq!(delta.removed.len(), 1);

    // Applying the difference to the old graph gives the new one.
    let key = |a: &narrative_graph::SeriesAggregate| {
        (
            a.subject.clone(),
            a.relation.clone(),
            a.object.clone(),
            a.polarity,
        )
    };
    let mut patched: Vec<_> = before
        .into_iter()
        .filter(|a| {
            let gone = delta.removed.iter().chain(&delta.changed);
            !gone.map(key).any(|k| k == key(a))
        })
        .chain(delta.added.clone())
        .chain(delta.changed.clone())
        .collect();
    let mut now = series.aggregates();
    patched.sort_by_key(key);
    now.sort_by_key(key);
    assert_eq!(patched, now);
}

#[test]
fn a_changed_context_reads_the_same_text_again() {
    let mut series = Series::new(Options::default());
    let text = "I loved Nora.";
    let plain = Context::default();
    series.refresh_chapter(position(0), text, &plain).unwrap();
    let narrated = Context::default().with_narrator("elena");
    let delta = series
        .refresh_chapter(position(0), text, &narrated)
        .unwrap();
    assert_eq!(delta.read, [position(0)]);
    assert_eq!(delta.added[0].subject, "elena");
    let again = series
        .refresh_chapter(position(0), text, &narrated.clone())
        .unwrap();
    assert!(again.read.is_empty());
}

#[test]
fn workers_do_not_change_the_result() {
    let mut alone = Series::new(Options::default());
    let expected = refresh(&mut alone, &CHAPTERS, 1);
    for workers in [0, 2, 4, 9] {
        let mut shared = Series::new(Options::default());
        assert_eq!(refresh(&mut shared, &CHAPTERS, workers), expected);
        assert_eq!(shared.aggregates(), alone.aggregates());
    }
}

#[test]
fn a_failed_refresh_changes_nothing() {
    for workers in [1, 3] {
        let mut series = Series::new(Options::default());
        refresh(&mut series, &CHAPTERS[..2], workers);
        let before = series.aggregates();
        let fine = Context::default();
        let broken = Context::default().with_resolved_mentions(vec![ResolvedMention {
            span: [0, 999],
            name: "Nora".into(),
            confidence: 1.0,
        }]);
        let inputs = [
            (0, "Dev loved Nora.", &fine),
            (1, "Dev hated Nora.", &broken),
            (2, "Dev feared Nora.", &fine),
        ]
        .map(|(chapter, text, context)| ChapterInput {
            position: position(chapter),
            text,
            context,
        });
        assert!(matches!(
            series.refresh_all(&inputs, workers),
            Err(NarrativeGraphError::InvalidEvidenceSpan([0, 999]))
        ));
        assert_eq!(series.aggregates(), before);
        assert!(series.chapter(position(2)).is_none());
    }
}
