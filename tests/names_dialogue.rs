use narrative_graph::{
    analyze_document_in, analyze_names_and_dialogue_in, analyze_names_and_speech,
    analyze_names_and_speech_in, CastMember, Context, Language, MentionKind, NamesAndSpeech,
    NamesDialogueAnalysis, NarrativeGraphError, Options, ResolvedSpeaker, WordBoundaries,
};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

fn projection(read: &NamesDialogueAnalysis) -> NamesAndSpeech {
    NamesAndSpeech {
        names: read
            .mentions
            .iter()
            .filter(|m| m.kind == MentionKind::Name)
            .map(|m| m.span)
            .collect(),
        spoken: read
            .dialogue
            .spoken_passages()
            .map(|(span, _)| span)
            .collect(),
    }
}

#[test]
fn names_and_dialogue_match_the_full_reader() {
    for (text, language) in [
        (
            "Mara met Julian at the station. \"I waited for you,\" Mara said. Julian answered, \"I came as soon as I could.\" She smiled.\n\nMara's brother asked whether Julian had left.",
            Language::English,
        ),
        ("“Where do you work?”\n\n“At the Archive.”", Language::English),
        (
            "Elena vio a Marco. \"Estoy aquí,\" dijo Elena. Marco respondió: \"Te esperaba.\"",
            Language::Spanish,
        ),
        ("李明说：“我来了。”王芳回答：“你好。”", Language::Chinese),
    ] {
        let opts = Options {
            language,
            ..Options::default()
        };
        let context = Context::default().with_threads(1);
        let full = analyze_document_in(text, &opts, &context).unwrap();
        let focused = analyze_names_and_dialogue_in(text, &opts, &context).unwrap();
        assert_eq!(focused.mentions, full.mentions, "mentions in {language:?}");
        assert_eq!(focused.dialogue.lines, full.dialogue.lines, "dialogue in {language:?}");
        assert_eq!(focused.dialogue.unattributed, full.dialogue.unattributed);
        assert!(focused.dialogue.responses.is_empty());
        assert_eq!(
            analyze_names_and_speech_in(text, &opts, &context).unwrap(),
            projection(&focused),
            "name and speech spans in {language:?}"
        );
    }
}

#[test]
fn speech_preserves_script_turns_and_interrupted_or_embedded_quotes() {
    let opts = Options::default();
    for text in [
        "MARA: Are you sure?\nJULES [quietly]: Yes.\nMARA: Then go.",
        "“Hurry,” said Nora to Marco, “or we'll miss it.”\n\nNora read “The Times” yesterday.",
        "Mara said, “When Julian said ‘wait here,’ I waited.”",
    ] {
        let read = analyze_names_and_dialogue_in(text, &opts, &Context::default()).unwrap();
        assert_eq!(
            analyze_names_and_speech(text, &opts).unwrap(),
            projection(&read),
            "{text}"
        );
    }
}

#[test]
fn caller_boundaries_leave_missing_words_and_hyphenated_names_intact() {
    let text = "She felt poor, always poor. Poor Jane greeted Jean-Luc. “Wait,” said Jane.";
    let span = |word: &str| {
        let start = text.find(word).unwrap();
        [start, start + word.len()]
    };
    let opts = Options::default();
    let context = Context::default();
    let expected = projection(&analyze_names_and_dialogue_in(text, &opts, &context).unwrap());
    assert_eq!(
        analyze_names_and_speech_in(text, &opts, &context).unwrap(),
        expected
    );
    for hints in [
        ["Poor", "Jane", "Jean-Luc", "Wait"].map(span),
        ["Ja", "ne", "Jean", "Luc"].map(span),
    ] {
        let words = WordBoundaries::new(text, hints).unwrap();
        assert_eq!(
            words.analyze_names_and_speech_in(&opts, &context).unwrap(),
            expected
        );
    }
}

#[test]
fn names_and_speech_honor_cast_aliases_and_supplied_context() {
    let text = "I met the night watchman at the gate. Nora waved.\n\n“Come in.”";
    let opts = Options {
        cast: vec![CastMember {
            id: "julian".into(),
            aliases: vec!["the night watchman".into(), "Nora".into()],
        }],
        aliases: [("Nora".into(), "nora_vale".into())].into(),
        ..Options::default()
    };
    let start = text.find("Come in.").unwrap();
    let context = Context::default()
        .with_narrator("mara")
        .with_resolved_speakers(vec![ResolvedSpeaker {
            quote: [start, start + "Come in.".len()],
            speaker: "julian".into(),
            confidence: 0.9,
        }]);
    let read = analyze_names_and_dialogue_in(text, &opts, &context).unwrap();
    assert_eq!(
        analyze_names_and_speech_in(text, &opts, &context).unwrap(),
        projection(&read)
    );
}

#[test]
fn names_and_speech_validate_inputs_and_honor_cancellation() {
    let text = "Éva said, “Wait.”";
    let invalid = Options {
        min_confidence: Some(1.5),
        ..Options::default()
    };
    assert!(matches!(
        analyze_names_and_speech(text, &invalid),
        Err(NarrativeGraphError::InvalidConfidenceThreshold(_))
    ));
    let opts = Options::default();
    let words = WordBoundaries::new(text, [[0, "Éva".len()]]).unwrap();
    let invalid = Context::default().with_resolved_speakers(vec![ResolvedSpeaker {
        quote: [1, 4],
        speaker: "eva".into(),
        confidence: 1.0,
    }]);
    let cancelled = Context::default().with_cancellation(Arc::new(AtomicBool::new(true)));
    for (context, error) in [
        (invalid, NarrativeGraphError::InvalidEvidenceSpan([1, 4])),
        (cancelled, NarrativeGraphError::Cancelled),
    ] {
        assert_eq!(
            analyze_names_and_speech_in(text, &opts, &context).unwrap_err(),
            error
        );
        assert_eq!(
            words
                .analyze_names_and_speech_in(&opts, &context)
                .unwrap_err(),
            error
        );
    }
}
