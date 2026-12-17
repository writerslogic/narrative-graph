use narrative_graph::{
    analyze_document, analyze_document_with_syntax, Dependency, Factuality, Modality,
    NarrativeGraphError, Options, Polarity, PropositionKind, PropositionLinkKind, RelationEvidence,
    SemanticRole, SourcePassage, SyntaxInference, SyntaxKind, SyntaxToken,
};

fn span(text: &str, word: &str) -> [usize; 2] {
    let start = text.find(word).unwrap();
    [start, start + word.len()]
}

#[test]
fn preserves_both_passage_owners_and_distinct_equal_content_occurrences() {
    let first = "Éva closed the gate.";
    let second = "Therefore, René left.";
    let text = format!("{first}\n\n{second}\n\n{first}");
    let document = analyze_document(&text, &Options::default()).unwrap();
    let start = first.len() + 2;
    let end = start + second.len();
    let passages = [
        SourcePassage {
            id: "a".into(),
            revision: 3,
            span: [0, first.len()],
        },
        SourcePassage {
            id: "b".into(),
            revision: 9,
            span: [start, end],
        },
        SourcePassage {
            id: "c".into(),
            revision: 2,
            span: [end + 2, text.len()],
        },
    ];
    let evidence = document.proposition_evidence(&text, &passages).unwrap();
    let [first_occurrence, _, second_occurrence] = evidence.propositions.as_slice() else {
        panic!("expected three occurrences");
    };
    assert_eq!(
        first_occurrence.proposition.canonical_key(&text),
        second_occurrence.proposition.canonical_key(&text)
    );
    assert_ne!(
        first_occurrence.predicate.span,
        second_occurrence.predicate.span
    );
    assert_eq!(second_occurrence.predicate.owner, Some(2));
    let [causal] = evidence.relations.as_slice() else {
        panic!("expected one causal relation");
    };
    assert_eq!(causal.link.kind, PropositionLinkKind::Cause);
    assert_eq!(causal.from.owner, Some(0));
    assert_eq!(causal.from.local, Some(span(first, "closed")));
    assert_eq!(causal.to.owner, Some(1));
    assert_eq!(causal.to.local, Some(span(second, "left")));
    assert_eq!(causal.cue.local, Some(span(second, "Therefore")));
    assert_eq!(evidence.passages[causal.to.owner.unwrap()].revision, 9);
    assert_eq!(evidence.coverage.cross_passage_links, 1);

    let partial = document
        .proposition_evidence(&text, &passages[1..])
        .unwrap();
    assert_eq!(partial.relations[0].from.span, causal.from.span);
    assert_eq!(partial.relations[0].from.owner, None);
    assert_eq!(partial.coverage.unowned_link_anchors, 1);
    let mut malformed = document;
    malformed.proposition_links[0].from = [0, 4];
    assert!(matches!(
        malformed.proposition_evidence(&text, &passages),
        Err(NarrativeGraphError::InvalidEvidenceSpan([0, 4]))
    ));
}

#[test]
fn labels_derived_calendar_order_without_a_causal_relation() {
    let text = "In 1904 Ada opened the gate.\n\nOn 1901-03-04 Robert inspected the gate.";
    let document = analyze_document(text, &Options::default()).unwrap();
    let evidence = document.proposition_evidence(text, &[]).unwrap();
    let [relation] = evidence.relations.as_slice() else {
        panic!("expected one ordering relation")
    };
    assert_eq!(relation.link.kind, PropositionLinkKind::Before);
    assert_eq!(relation.from.span, span(text, "inspected"));
    assert_eq!(relation.to.span, span(text, "opened"));
    assert_eq!(
        relation.evidence,
        RelationEvidence::ComparisonOfCalendarAnchors
    );
}

#[test]
fn matches_a_prior_state_only_to_an_independent_grounded_earlier_assertion() {
    for (first, second, count) in [
        (
            "In 1901, Nora was restless.",
            "In 1904, Nora changed from restless to calm.",
            1,
        ),
        (
            "In 1904, Nora was restless.",
            "In 1901, Nora changed from restless to calm.",
            0,
        ),
        (
            "In 1901, Nora may have been restless.",
            "In 1904, Nora changed from restless to calm.",
            0,
        ),
        (
            "In 1901, Nora was restless.",
            "In 1904, Dev changed from restless to calm.",
            0,
        ),
        ("", "Nora changed from restless to calm.", 0),
    ] {
        let text = format!("{first}\n\n{second}");
        let document = analyze_document(&text, &Options::default()).unwrap();
        let evidence = document.proposition_evidence(&text, &[]).unwrap();
        assert_eq!(evidence.earlier_state_matches.len(), count, "{text}");
        assert!(evidence
            .relations
            .iter()
            .all(|link| link.link.kind != PropositionLinkKind::Cause));
    }
}

#[test]
fn shares_controller_and_scope_across_alternative_interpretations() {
    use Dependency as D;
    use SyntaxKind as K;

    let text = "Éva ordered Luc to leave and not return.";
    let make = |word, head, kind, dependency| SyntaxToken {
        span: span(text, word),
        head,
        kind,
        dependency,
    };
    let tokens = [
        make("Éva", 1, K::Nominal, D::Subject),
        make("ordered", 1, K::Verb, D::Root),
        make("Luc", 1, K::Nominal, D::Object),
        make("to", 4, K::Other, D::Auxiliary),
        make("leave", 1, K::Infinitive, D::OpenComplement),
        make("and", 4, K::Other, D::Coordinator),
        make("not", 7, K::Other, D::Negation),
        make("return", 4, K::Infinitive, D::Conjunct),
        make(".", 1, K::Punctuation, D::Other),
    ];
    let independent = analyze_document_with_syntax(
        text,
        &Options::default(),
        &tokens,
        SyntaxInference::Independent,
    )
    .unwrap();
    assert!(independent.propositions[1].arguments.is_empty());
    assert_eq!(independent.propositions[1].factuality, Factuality::Asserted);
    let joint =
        analyze_document_with_syntax(text, &Options::default(), &tokens, SyntaxInference::Joint)
            .unwrap();
    let [order, departure, returning] = joint.propositions.as_slice() else {
        panic!("wrong occurrence count")
    };
    assert_eq!(order.kind, PropositionKind::Communication);
    for p in [departure, returning] {
        assert_eq!(p.factuality, Factuality::Embedded);
        assert_eq!(p.modality, Modality::Intended);
        assert_eq!(p.arguments[0].role, SemanticRole::Agent);
        assert_eq!(p.arguments[0].span, span(text, "Luc"));
        assert_eq!(p.arguments[0].entity.as_deref(), Some("luc"));
    }
    assert_eq!(departure.polarity, Polarity::Asserted);
    assert_eq!(returning.polarity, Polarity::Denied);
    assert!(joint
        .proposition_links
        .iter()
        .any(|l| l.kind == PropositionLinkKind::Content
            && l.from == order.predicate
            && l.to == departure.predicate
            && l.cue == tokens[3].span));
}

#[test]
fn syntax_decoding_uses_supplied_identity_evidence() {
    use narrative_graph::{analyze_document_with_syntax_in, Context, ResolvedMention};
    use Dependency as D;
    use SyntaxKind as K;

    let text = "Nora met Elena. The old smuggler loved Victor.";
    let token = |word, head, kind, dependency| SyntaxToken {
        span: span(text, word),
        head,
        kind,
        dependency,
    };
    let syntax = [
        token("The", 2, K::Other, D::Other),
        token("old", 2, K::Adjective, D::Other),
        token("smuggler", 3, K::Nominal, D::Subject),
        token("loved", 3, K::Verb, D::Root),
        token("Victor", 3, K::Nominal, D::Object),
    ];
    let context = Context::default().with_resolved_mentions(vec![ResolvedMention {
        span: span(text, "The old smuggler"),
        name: "Nora".into(),
        confidence: 0.9,
    }]);
    let document = analyze_document_with_syntax_in(
        text,
        &Options::default(),
        &context,
        &syntax,
        SyntaxInference::Joint,
    )
    .unwrap();
    let love = document
        .propositions
        .iter()
        .find(|p| p.predicate == span(text, "loved"))
        .unwrap();
    assert!(love
        .arguments
        .iter()
        .any(|a| { a.role == SemanticRole::Agent && a.entity.as_deref() == Some("nora") }));
}

#[test]
fn joint_decoding_preserves_a_grounded_actor_when_syntax_calls_it_time() {
    use Dependency as D;
    use SyntaxKind as K;

    let text = "Luc left.";
    let syntax = [
        SyntaxToken {
            span: span(text, "Luc"),
            head: 1,
            kind: K::Nominal,
            dependency: D::Temporal,
        },
        SyntaxToken {
            span: span(text, "left"),
            head: 1,
            kind: K::Verb,
            dependency: D::Root,
        },
    ];
    let document =
        analyze_document_with_syntax(text, &Options::default(), &syntax, SyntaxInference::Joint)
            .unwrap();
    let [departure] = document.propositions.as_slice() else {
        panic!("expected one departure");
    };
    assert!(departure.arguments.iter().any(|a| {
        a.role == SemanticRole::Agent
            && a.span == span(text, "Luc")
            && a.entity.as_deref() == Some("luc")
    }));
    assert!(!departure
        .arguments
        .iter()
        .any(|a| a.role == SemanticRole::Time));
}

#[test]
fn grounds_unattributed_quote_from_its_reported_content_attachment() {
    use Dependency as D;
    use SyntaxKind as K;

    let text = "“I left,” Nora claimed.";
    let token = |word, head, kind, dependency| SyntaxToken {
        span: span(text, word),
        head,
        kind,
        dependency,
    };
    let syntax = [
        token("I", 1, K::Nominal, D::Subject),
        token("left", 3, K::Verb, D::Complement),
        token("Nora", 3, K::Nominal, D::Subject),
        token("claimed", 3, K::Verb, D::Root),
        token(".", 3, K::Punctuation, D::Other),
    ];
    let shared =
        analyze_document_with_syntax(text, &Options::default(), &syntax, SyntaxInference::Shared)
            .unwrap();
    // Only the syntax shows that “claimed” reports the quotation; without it Nora is a likely guess.
    assert!(shared.dialogue.lines[0].tag_span.is_none());
    assert!(shared.dialogue.lines[0].confidence.unwrap() < 0.85);
    let joint =
        analyze_document_with_syntax(text, &Options::default(), &syntax, SyntaxInference::Joint)
            .unwrap();
    let quoted = &joint.propositions[0];
    assert_eq!(quoted.factuality, Factuality::Reported);
    assert_eq!(quoted.speaker.as_deref(), Some("nora"));
    assert_eq!(quoted.arguments[0].entity.as_deref(), Some("nora"));
    assert_eq!(quoted.predicate, span(text, "left"));
    assert!(joint.dialogue.lines[0].tag_span.is_none());
}

#[test]
fn rejects_invalid_multibyte_tokens_and_cyclic_dependencies() {
    let text = "Éva left";
    let mut tokens = [
        SyntaxToken {
            span: [0, 4],
            head: 1,
            kind: SyntaxKind::Nominal,
            dependency: Dependency::Subject,
        },
        SyntaxToken {
            span: [5, 9],
            head: 1,
            kind: SyntaxKind::Verb,
            dependency: Dependency::Root,
        },
    ];
    let run = |tokens: &[SyntaxToken]| {
        analyze_document_with_syntax(text, &Options::default(), tokens, SyntaxInference::Joint)
    };
    assert!(run(&tokens).is_ok());
    tokens[0].span[0] = 1;
    assert!(matches!(
        run(&tokens),
        Err(NarrativeGraphError::InvalidSyntax(0))
    ));
    tokens[0].span[0] = 0;
    tokens[1].head = 0;
    tokens[1].dependency = Dependency::Object;
    assert!(matches!(
        run(&tokens),
        Err(NarrativeGraphError::InvalidSyntax(0))
    ));
}

#[test]
fn an_unidentified_speakers_causal_claim_keeps_its_passage_and_scope() {
    let text = "“The road flooded because the dam broke,” someone said.";
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    let (document, trace) = analyze_document_with_hypotheses(
        text,
        &Options::default(),
        Resolution::Tracker,
        QuoteMerging::Reconstructed,
    )
    .unwrap();
    assert_eq!(
        trace.quotes[0].reporting_subject,
        Some(span(text, "someone"))
    );
    let line = &document.dialogue.lines[0];
    assert!(line.speaker.is_none());
    assert_eq!(
        line.spoken_spans,
        [span(text, "“The road flooded because the dam broke,”")]
    );
    let passages = [SourcePassage {
        id: "road".into(),
        revision: 1,
        span: [0, text.len()],
    }];
    let evidence = document.proposition_evidence(text, &passages).unwrap();
    assert_eq!(evidence.coverage.unattributed_quoted_propositions, 2);
    let link = evidence
        .relations
        .iter()
        .find(|r| r.link.kind == PropositionLinkKind::Cause)
        .unwrap();
    assert_eq!(link.from.span, span(text, "broke"));
    assert_eq!(link.to.span, span(text, "flooded"));
    assert_eq!(link.cue.span, span(text, "because"));
    assert_eq!(link.cue.owner, Some(0));
    for predicate in [link.from.span, link.to.span] {
        let p = evidence
            .propositions
            .iter()
            .find(|p| p.predicate.span == predicate)
            .unwrap();
        assert_eq!(p.proposition.factuality, Factuality::Reported);
        assert!(p.proposition.speaker.is_none());
        assert_eq!(p.utterance.as_ref().unwrap().owner, Some(0));
    }
}

#[test]
fn overlap_links_run_governing_to_subordinate_on_every_backend() {
    use Dependency as D;
    use SyntaxKind as K;

    let text = "Mira waved when Odo arrived.";
    let token = |word, head, kind, dependency| SyntaxToken {
        span: span(text, word),
        head,
        kind,
        dependency,
    };
    let syntax = [
        token("Mira", 1, K::Nominal, D::Subject),
        token("waved", 1, K::Verb, D::Root),
        token("when", 4, K::Other, D::Marker),
        token("Odo", 4, K::Nominal, D::Subject),
        token("arrived", 1, K::Verb, D::Clause),
        token(".", 1, K::Punctuation, D::Other),
    ];
    let options = Options::default();
    let documents = [
        analyze_document(text, &options).unwrap(),
        analyze_document_with_syntax(text, &options, &syntax, SyntaxInference::Shared).unwrap(),
        analyze_document_with_syntax(text, &options, &syntax, SyntaxInference::Joint).unwrap(),
    ];
    for document in &documents {
        let overlaps: Vec<_> = document
            .proposition_links
            .iter()
            .filter(|l| l.kind == PropositionLinkKind::Overlap)
            .map(|l| (l.from, l.to))
            .collect();
        assert_eq!(overlaps, [(span(text, "waved"), span(text, "arrived"))]);
    }
}
