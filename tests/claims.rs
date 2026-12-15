use narrative_graph::{
    analyze_document, DocumentAnalysis, FactOccurrence, Factuality, MentionKind, Options, Polarity,
    Rejection, Selection,
};

fn read(text: &str, opts: &Options) -> DocumentAnalysis {
    analyze_document(text, opts).unwrap()
}

fn with(selection: Selection) -> Options {
    Options {
        selection,
        ..Options::default()
    }
}

fn fact<'a>(document: &'a DocumentAnalysis, relation: &str) -> &'a FactOccurrence {
    let found: Vec<_> = document
        .timeline
        .iter()
        .filter(|f| f.candidate.relation == relation)
        .collect();
    assert_eq!(found.len(), 1, "{relation}: {:?}", document.timeline);
    found[0]
}

#[test]
fn a_claim_keeps_who_makes_it_and_whether_it_holds() {
    for (sentence, factuality, speaker, stated) in [
        ("Elena loved Victor.", Factuality::Asserted, None, true),
        (
            "Nora knew that Elena loved Victor.",
            Factuality::Asserted,
            None,
            true,
        ),
        (
            "Nora said that Elena loved Victor.",
            Factuality::Reported,
            Some("nora"),
            true,
        ),
        (
            "According to Nora, Elena loved Victor.",
            Factuality::Reported,
            Some("nora"),
            true,
        ),
        (
            "Elena loved Victor, according to the papers.",
            Factuality::Reported,
            None,
            true,
        ),
        (
            "\"Elena loved Victor,\" Nora lied.",
            Factuality::Embedded,
            Some("nora"),
            false,
        ),
        (
            "Nora dreamed that Elena loved Victor.",
            Factuality::Embedded,
            None,
            false,
        ),
        (
            "Nora imagined Elena loved Victor.",
            Factuality::Embedded,
            None,
            false,
        ),
        (
            "Nora denied that Elena loved Victor.",
            Factuality::Embedded,
            None,
            false,
        ),
    ] {
        let document = read(sentence, &Options::default());
        let loves = fact(&document, "loves");
        assert_eq!(loves.factuality, factuality, "{sentence}");
        assert_eq!(loves.speaker.as_deref(), speaker, "{sentence}");
        let mut aggregates = document.analysis.aggregates.iter();
        assert_eq!(
            aggregates.any(|a| a.relation == "loves"),
            stated,
            "{sentence}"
        );
        assert_eq!(loves.calibrated_confidence.is_some(), stated, "{sentence}");
    }
}

#[test]
fn a_quoted_lie_is_the_speakers_claim_and_not_the_narrators() {
    let text = "Nora crossed the yard. \"Victor killed Marcus,\" Nora said. Victor loved Elena.";
    let document = read(text, &Options::default());
    let killed = fact(&document, "killed");
    assert_eq!(killed.factuality, Factuality::Reported);
    assert_eq!(killed.speaker.as_deref(), Some("nora"));
    let aggregate = |relation: &str| {
        document
            .analysis
            .aggregates
            .iter()
            .find(|a| a.relation == relation)
            .unwrap()
    };
    assert!(aggregate("killed").reported);
    assert!(!aggregate("loves").reported);

    let precise = read(text, &with(Selection::HighPrecision));
    assert!(precise
        .timeline
        .iter()
        .all(|f| f.candidate.relation == "loves"));
    assert_eq!(precise.analysis.aggregates.len(), 1);
}

#[test]
fn selection_decides_whether_an_imagined_relation_reaches_the_graph() {
    let text = "Nora dreamed that Elena loved Victor.";
    for (selection, aggregates) in [
        (Selection::HighPrecision, 0),
        (Selection::Standard, 0),
        (Selection::Discovery, 1),
    ] {
        let options = with(selection);
        let document = read(text, &options);
        assert_eq!(
            document.analysis.aggregates.len(),
            aggregates,
            "{selection:?}"
        );
        let direct = narrative_graph::extract_aggregates(text, &options).unwrap();
        assert_eq!(direct.len(), aggregates, "{selection:?}");
    }
}

#[test]
fn evidence_spans_locate_the_sentence_the_cue_and_both_participants() {
    let text = "Élena smiled. Mrs. Finch met Victor. She loved Victor.";
    let document = read(text, &Options::default());
    let loves = fact(&document, "loves");
    let evidence = loves.evidence.as_ref().unwrap();
    let at = |[start, end]: [usize; 2]| &text[start..end];
    assert_eq!(at(evidence.sentence), "She loved Victor.");
    assert_eq!(at(evidence.cue), "loved");
    assert_eq!(at(evidence.subject.span), "She");
    assert_eq!(evidence.subject.kind, MentionKind::Pronoun);
    assert_eq!(at(evidence.object.span), "Victor");
    assert_eq!(evidence.object.kind, MentionKind::Name);
    assert_eq!(evidence.object.supplied, None);
}

#[test]
fn a_symmetric_relation_is_one_edge_in_either_direction() {
    let text = "Nora is Elena's friend. Elena is Nora's friend.";
    let document = read(text, &Options::default());
    let [friends] = document.analysis.aggregates.as_slice() else {
        panic!("{:?}", document.analysis.aggregates);
    };
    assert_eq!(
        (friends.subject.as_str(), friends.object.as_str()),
        ("elena", "nora")
    );
    assert_eq!(friends.spans.len(), 2);
    for f in &document.timeline {
        let evidence = f.evidence.as_ref().unwrap();
        let [start, end] = evidence.subject.span;
        assert_eq!(&text[start..end], "Elena");
    }

    let denied = read(
        "Elena married Bram. Bram never married Elena.",
        &Options::default(),
    );
    assert_eq!(denied.analysis.conflicts.len(), 1);

    let rejected = read(
        text,
        &Options {
            rejections: vec![Rejection {
                subject: "nora".into(),
                relation: "friend_of".into(),
                object: "elena".into(),
            }],
            ..Options::default()
        },
    );
    assert!(rejected.timeline.is_empty() && rejected.analysis.aggregates.is_empty());
}

#[test]
fn a_directed_relation_keeps_its_direction() {
    let document = read("Nora loved Elena. Elena loved Nora.", &Options::default());
    assert_eq!(document.analysis.aggregates.len(), 2);
}

#[test]
fn relations_point_at_characters_that_exist_after_identities_merge() {
    let text = "Edward Voss loved Nora Finch. Mr. Voss smiled at her. Ned Voss hated Dev Rao. \
                Voss met Nora Finch. Ned sighed. Edward left. \"Go,\" said Mr. Voss to Nora.";
    let document = read(text, &Options::default());
    let known: Vec<_> = document.characters.iter().map(|c| c.id.as_str()).collect();
    assert!(!document.timeline.is_empty());
    for f in &document.timeline {
        for id in [&f.candidate.subject, &f.candidate.object] {
            assert!(known.contains(&id.as_str()), "{id} is not in {known:?}");
        }
        assert_ne!(f.candidate.subject, f.candidate.object);
    }
}

#[test]
fn a_relationship_that_ends_and_resumes_is_not_a_contradiction() {
    let text = "Nora and Elena were friends. Nora and Elena were no longer friends. \
                Nora and Elena were friends again.";
    let document = read(text, &Options::default());
    let states: Vec<_> = document
        .relationship_history("nora", "elena")
        .map(|f| (f.polarity, f.ends_state))
        .collect();
    assert_eq!(
        states,
        [
            (Polarity::Asserted, false),
            (Polarity::Denied, true),
            (Polarity::Asserted, false)
        ]
    );
    assert!(document.analysis.conflicts.is_empty());
}
