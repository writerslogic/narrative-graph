use narrative_graph::{
    analyze_document, DialogueResponseKind, Factuality, NarrativeGraphError, Options, SemanticRole,
    SourcePassage,
};

fn source(text: &str, [start, end]: [usize; 2]) -> &str {
    &text[start..end]
}

#[test]
fn passage_owners_and_unknown_speakers_survive_a_fragment_answer() {
    let text = "“Where do you work?”\n\n“At the Archive.”";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let [response] = doc.dialogue.responses.as_slice() else {
        panic!("{:?}", doc.dialogue)
    };
    assert_eq!(response.kind, DialogueResponseKind::Answer);
    assert_eq!(source(text, response.cue), "At");
    assert_eq!(source(text, response.antecedent), "work");
    assert_eq!(response.utterance, doc.dialogue.lines[1].span);
    let arg = response.argument.as_ref().unwrap();
    assert_eq!(
        (arg.role, source(text, arg.span)),
        (SemanticRole::Location, "At the Archive")
    );
    assert!(arg.entity.is_none());
    assert!(doc.dialogue.lines.iter().all(|line| line.speaker.is_none()));
    assert_eq!(doc.propositions.len(), 1);
    assert_eq!(doc.propositions[0].factuality, Factuality::Question);
    let passages: Vec<_> = doc
        .dialogue
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| SourcePassage {
            id: i.to_string(),
            revision: 1,
            span: line.span,
        })
        .collect();
    let evidence = doc.proposition_evidence(text, &passages).unwrap();
    let owned = &evidence.responses[0];
    assert_eq!(
        (
            owned.antecedent.owner,
            owned.utterance.owner,
            owned.cue.owner,
            owned.argument.unwrap().owner
        ),
        (Some(0), Some(1), Some(1), Some(1))
    );
    assert_eq!(evidence.coverage.cross_passage_responses, 1);

    let mut malformed = doc;
    malformed.dialogue.responses[0].cue = malformed.propositions[0].predicate;
    assert!(matches!(
        malformed.proposition_evidence(text, &passages),
        Err(NarrativeGraphError::InvalidEvidenceSpan(_))
    ));
}

#[test]
fn interrupted_responses_anchor_the_fragment_in_the_physical_spoken_piece() {
    let text = "“Where do you work?” Ada asked.\n\n“At the Archive,” Ben said, “for nine years.”";
    let mut doc = analyze_document(text, &Options::default()).unwrap();
    let line = &doc.dialogue.lines[1];
    let spoken = line.spoken_spans[0];
    let r = &doc.dialogue.responses[0];
    assert_eq!(r.utterance, line.span);
    assert_eq!(line.spoken_spans.len(), 2);
    assert_eq!(
        source(text, r.argument.as_ref().unwrap().span),
        "At the Archive"
    );
    let pass = [SourcePassage {
        id: "reply".into(),
        revision: 1,
        span: spoken,
    }];
    let evidence = doc.proposition_evidence(text, &pass).unwrap();
    assert_eq!(evidence.responses[0].utterance.owner, None);
    assert_eq!(evidence.responses[0].argument.unwrap().owner, Some(0));
    doc.dialogue.responses[0].cue = line.tag_span.unwrap();
    assert!(matches!(
        doc.proposition_evidence(text, &pass),
        Err(NarrativeGraphError::InvalidEvidenceSpan(_))
    ));
}

#[test]
fn qualifier_ownership_and_invalid_cues_are_checked_on_the_quoted_claim() {
    let text = "“You had opened the hatch,” Ada said.\n\n“No,” Ben replied.";
    let mut doc = analyze_document(text, &Options::default()).unwrap();
    let pass = [SourcePassage {
        id: "claim".into(),
        revision: 1,
        span: doc.dialogue.lines[0].span,
    }];
    let evidence = doc.proposition_evidence(text, &pass).unwrap();
    let predicate = &evidence.propositions[0];
    let q = &predicate.qualifiers[0];
    assert_eq!(q.owner, Some(0));
    assert_eq!(source(text, q.span), "had opened");
    assert_eq!(
        predicate.predicate.span,
        evidence.responses[0].antecedent.span
    );
    doc.propositions[0].qualifiers[0].cue = [1, 4];
    assert!(matches!(
        doc.proposition_evidence(text, &pass),
        Err(NarrativeGraphError::InvalidEvidenceSpan(_))
    ));
}

#[test]
fn explicit_rejection_and_correction_refer_to_reported_claims() {
    for (reply, kind, replacement) in [
        ("No,", DialogueResponseKind::Rejection, None),
        (
            "No, I closed the hatch,",
            DialogueResponseKind::Correction,
            Some("closed"),
        ),
        (
            "Actually, I closed the hatch,",
            DialogueResponseKind::Correction,
            Some("closed"),
        ),
        (
            "No, I collected the mail,",
            DialogueResponseKind::Rejection,
            None,
        ),
    ] {
        let text = format!("“You opened the hatch,” Ada said.\n\n“{reply}” Ben replied.");
        let doc = analyze_document(&text, &Options::default()).unwrap();
        let [r] = doc.dialogue.responses.as_slice() else {
            panic!("{reply}: {doc:?}")
        };
        assert_eq!(r.kind, kind);
        assert_eq!(r.replacement.map(|s| source(&text, s)), replacement);
        assert_eq!(source(&text, r.antecedent), "opened");
        assert_eq!(
            doc.propositions
                .iter()
                .find(|p| p.predicate == r.antecedent)
                .unwrap()
                .factuality,
            Factuality::Reported
        );
        assert_eq!(doc.dialogue.lines[1].speaker.as_deref(), Some("ben"));
        if let Some(repaired) = r.replacement {
            let p = doc
                .propositions
                .iter()
                .find(|p| p.predicate == repaired)
                .unwrap();
            assert_eq!(p.speaker.as_deref(), Some("ben"));
            assert!(!p.is_positive_narrator_assertion());
        }
    }
}

#[test]
fn a_speaker_can_explicitly_correct_their_own_previous_claim() {
    let text = "“I opened the hatch,” Ada said.\n\n“No, I closed the hatch,” Ada added.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let [r] = doc.dialogue.responses.as_slice() else {
        panic!("{:?}", doc.dialogue)
    };
    assert_eq!(r.kind, DialogueResponseKind::Correction);
    assert_eq!(source(text, r.antecedent), "opened");
    assert_eq!(source(text, r.replacement.unwrap()), "closed");
    assert!(doc
        .dialogue
        .lines
        .iter()
        .all(|line| line.speaker.as_deref() == Some("ada")));
}

#[test]
fn yes_no_and_temporal_answers_fill_compatible_questions() {
    for (ask, reply, role) in [
        ("Did you open the hatch?", "No.", None),
        ("Did you open the hatch?", "Yes.", None),
        (
            "When did you arrive?",
            "Tomorrow.",
            Some(SemanticRole::Time),
        ),
        ("When did you arrive?", "At noon.", Some(SemanticRole::Time)),
    ] {
        let text = format!("“{ask}” Ada asked.\n\n“{reply}” Ben replied.");
        let doc = analyze_document(&text, &Options::default()).unwrap();
        let [r] = doc.dialogue.responses.as_slice() else {
            panic!("{ask} {reply}: {doc:?}")
        };
        assert_eq!(r.kind, DialogueResponseKind::Answer, "{ask} {reply}");
        assert_eq!(r.argument.as_ref().map(|a| a.role), role, "{ask} {reply}");
    }
}

#[test]
fn ambiguous_incompatible_or_unspoken_responses_produce_no_link() {
    for text in [
        "“Where do you work?” Ada asked.\n\n“At noon,” said Ben.",
        "“Where do you work?” Ada asked.\n\n“At the Archive?” said Ben.",
        "“Where do you work?” Ada asked.\n\n“No,” said Ben.",
        "“Where do you work?” Ada asked.\n\n“In fact,” said Ben.",
        "“Where do you work and when do you eat?” Ada asked.\n\n“At home,” said Ben.",
        "“Where do you work? How often?” Ada asked.\n\n“At home,” said Ben.",
        "“Did you wear red or blue?” Ada asked.\n\n“Yes,” said Ben.",
        "“Where do you work?” Ada asked.\n\nBen was silent.",
        "“Where do you work?” Ada asked.\n\nThe train crossed the border.\n\n“At the Archive,” said Ben.",
        "“Where do you work?”\n\n***\n\n“At the Archive.”",
        "“You opened the hatch,” Ada said.\n\n“No problem,” Ben replied.",
        "“You opened the hatch,” Ada said.\n\n“Actually, I collected the mail,” Ben replied.",
    ] {
        let doc=analyze_document(text,&Options::default()).unwrap();
        assert!(doc.dialogue.responses.is_empty(), "{text}: {:?}", doc.dialogue.responses);
    }
}

#[cfg(feature = "json")]
#[test]
fn earlier_serialized_documents_read_with_empty_additive_evidence() {
    let text = "“Where do you work?”\n\n“At the Archive.”";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let mut json = serde_json::to_value(doc).unwrap();
    json["dialogue"]
        .as_object_mut()
        .unwrap()
        .remove("responses");
    for p in json["propositions"].as_array_mut().unwrap() {
        p.as_object_mut().unwrap().remove("qualifiers");
    }
    let restored: narrative_graph::DocumentAnalysis = serde_json::from_value(json).unwrap();
    assert!(restored.dialogue.responses.is_empty());
    assert!(restored
        .propositions
        .iter()
        .all(|p| p.qualifiers.is_empty()));
}
