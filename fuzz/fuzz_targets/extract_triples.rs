#![no_main]

use libfuzzer_sys::fuzz_target;
use narrative_graph::{analyze_document, Context, Language, MentionKind, Options, WordBoundaries};

const MAX_INPUT_BYTES: usize = 16 * 1024;

fuzz_target!(|data: &[u8]| {
    let bounded = &data[..data.len().min(MAX_INPUT_BYTES)];
    let text = String::from_utf8_lossy(bounded);
    let mut chinese = Options {
        language: Language::Chinese,
        ..Options::default()
    };
    let chars: Vec<char> = text.chars().collect();
    for pair in chars.chunks(2).take(8) {
        let key: String = pair.iter().collect();
        chinese.aliases.insert(key.clone(), key);
    }
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| {
            let start = word.as_ptr() as usize - text.as_ptr() as usize;
            [start, start + word.len()]
        });
    let boundaries = WordBoundaries::new(&text, words).unwrap();
    for opts in [Options::default(), chinese] {
        let document = analyze_document(&text, &opts).expect("default options are valid");
        let spans = boundaries
            .analyze_names_and_speech_in(&opts, &Context::default())
            .unwrap();
        assert!(spans.names.into_iter().eq(document
            .mentions
            .iter()
            .filter(|m| m.kind == MentionKind::Name)
            .map(|m| m.span)));
        assert!(spans
            .spoken
            .into_iter()
            .eq(document.dialogue.spoken_passages().map(|(span, _)| span)));
        for [start, end] in document
            .timeline
            .iter()
            .map(|f| f.candidate.span)
            .chain(document.events.iter().map(|e| e.span))
            .chain(document.events.iter().map(|e| e.trigger))
            .chain(document.propositions.iter().flat_map(|p| {
                [p.span, p.predicate]
                    .into_iter()
                    .chain(p.utterance)
                    .chain(p.arguments.iter().map(|a| a.span))
            }))
            .chain(
                document
                    .proposition_links
                    .iter()
                    .flat_map(|l| [l.from, l.to, l.cue]),
            )
            .chain(document.knowledge.iter().flat_map(|k| [k.span, k.content]))
            .chain(document.mentions.iter().map(|m| m.span))
            .chain(document.dialogue.lines.iter().flat_map(|line| {
                [line.span]
                    .into_iter()
                    .chain(line.spoken_spans.iter().copied())
            }))
        {
            assert!(text.get(start..end).is_some());
        }
        for link in &document.proposition_links {
            for endpoint in [link.from, link.to] {
                assert!(document
                    .propositions
                    .binary_search_by_key(&endpoint, |p| p.predicate)
                    .is_ok());
            }
        }
    }
});
