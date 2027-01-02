use narrative_graph::{
    analyze_document, CastMember, ChapterPosition, DocumentAnalysis, Factuality, Modality, Options,
    Polarity, Proposition, PropositionKind, PropositionLinkKind, PropositionQualifierKind,
    SemanticRole, Series,
};

fn read(text: &str) -> DocumentAnalysis {
    analyze_document(text, &Options::default()).unwrap()
}

fn source(text: &str, [start, end]: [usize; 2]) -> &str {
    &text[start..end]
}

fn predicate<'a>(doc: &'a DocumentAnalysis, text: &str, word: &str) -> &'a Proposition {
    doc.propositions
        .iter()
        .find(|p| source(text, p.predicate) == word)
        .unwrap_or_else(|| panic!("missing predicate {word}"))
}

fn has(doc: &DocumentAnalysis, text: &str, verb: &str, role: SemanticRole, phrase: &str) -> bool {
    predicate(doc, text, verb)
        .arguments
        .iter()
        .any(|a| a.role == role && source(text, a.span) == phrase)
}

/// Every link as (kind, from, to, cue).
fn links<'a>(
    doc: &DocumentAnalysis,
    text: &'a str,
) -> Vec<(PropositionLinkKind, &'a str, &'a str, &'a str)> {
    doc.proposition_links
        .iter()
        .map(|l| {
            (
                l.kind,
                source(text, l.from),
                source(text, l.to),
                source(text, l.cue),
            )
        })
        .collect()
}

fn assert_no_link(text: &str, kind: PropositionLinkKind) {
    let doc = read(text);
    assert!(
        doc.proposition_links.iter().all(|l| l.kind != kind),
        "{text}"
    );
}

#[test]
fn localizes_open_class_predicates_and_their_grammatical_roles() {
    let decorated = "👩‍👧 Zoë was in the cellar. Someone locked the door.";
    let doc = read(decorated);
    assert!(has(&doc, decorated, "was", SemanticRole::Subject, "Zoë"));
    assert!(has(
        &doc,
        decorated,
        "was",
        SemanticRole::Location,
        "in the cellar"
    ));
    doc.validate_ranges(decorated).unwrap();
    let departure = "Zoë withdrew from the cellar.";
    assert!(has(
        &read(departure),
        departure,
        "withdrew",
        SemanticRole::Source,
        "the cellar"
    ));

    let text = "The purple shed collapsed after the bell rang. The latch was uncrimped by Selma. Selma reknurled the dial with a brass file. A painted wooden ladder lay against the wall.";
    let doc = read(text);
    assert_eq!(
        doc.propositions
            .iter()
            .map(|p| source(text, p.predicate))
            .collect::<Vec<_>>(),
        ["collapsed", "rang", "uncrimped", "reknurled", "lay"]
    );
    assert!(has(
        &doc,
        text,
        "uncrimped",
        SemanticRole::Patient,
        "The latch"
    ));
    assert!(predicate(&doc, text, "uncrimped")
        .arguments
        .iter()
        .any(|a| a.role == SemanticRole::Agent && a.entity.as_deref() == Some("selma")));
    assert!(has(
        &doc,
        text,
        "reknurled",
        SemanticRole::Theme,
        "the dial"
    ));
    assert!(has(
        &doc,
        text,
        "reknurled",
        SemanticRole::Instrument,
        "a brass file"
    ));
    let temporal = links(&doc, text)
        .into_iter()
        .find(|l| l.0 == PropositionLinkKind::Before);
    assert_eq!(
        temporal,
        Some((PropositionLinkKind::Before, "rang", "collapsed", "after"))
    );
    assert!(read("The moon above the ruined tower.")
        .propositions
        .is_empty());
}

#[test]
fn separates_attitudes_negation_questions_and_actual_assertions() {
    let text = "Elena promised to reknurl the dial. She asked whether the switch worked. Did Elena leave? Elena might not close it. The drawer was not red. The engineer did not sand the seam or replace the screws.";
    let doc = read(text);
    assert_eq!(
        predicate(&doc, text, "promised").kind,
        PropositionKind::Commitment
    );
    let obligation = predicate(&doc, text, "reknurl");
    assert_eq!(
        (obligation.factuality, obligation.modality),
        (Factuality::Embedded, Modality::Intended)
    );
    assert_eq!(obligation.arguments[0].entity.as_deref(), Some("elena"));
    for word in ["worked", "leave"] {
        assert_eq!(predicate(&doc, text, word).factuality, Factuality::Question);
    }
    assert_eq!(predicate(&doc, text, "close").modality, Modality::Possible);
    for word in ["close", "was", "sand", "replace"] {
        assert_eq!(predicate(&doc, text, word).polarity, Polarity::Denied);
    }
    assert!(has(&doc, text, "was", SemanticRole::State, "red"));
    assert_eq!(
        predicate(&doc, text, "replace").factuality,
        Factuality::Asserted
    );
    assert!(doc.proposition_links.iter().any(
        |link| link.kind == PropositionLinkKind::Content && source(text, link.cue) == "whether"
    ));
}

#[test]
fn keeps_explicit_cause_and_conditions_in_their_source_scope() {
    let text = "If the switch fails, Nora will close the hatch. Nora will intervene only if the pressure rises. The cord snapped, causing the weight to drop. Consequently, the floor cracked.";
    let doc = read(text);
    for link in [
        (PropositionLinkKind::Condition, "fails", "close", "If"),
        (
            PropositionLinkKind::Prerequisite,
            "rises",
            "intervene",
            "only if",
        ),
        (PropositionLinkKind::Cause, "snapped", "drop", "causing"),
    ] {
        assert!(links(&doc, text).contains(&link), "{link:?}");
    }
    for word in ["fails", "close", "rises", "intervene"] {
        assert_eq!(
            predicate(&doc, text, word).factuality,
            Factuality::Hypothetical
        );
    }
    let scoped = "Nora told Dev that the lamp was dim because the relay melted.";
    let doc = read(scoped);
    let cause = doc
        .proposition_links
        .iter()
        .find(|link| link.kind == PropositionLinkKind::Cause)
        .unwrap();
    assert_eq!(source(scoped, cause.to), "was");
    assert_eq!(
        predicate(&doc, scoped, "melted").factuality,
        Factuality::Embedded
    );

    for separator in [" ", "\n\n"] {
        let cross = format!("The battery failed.{separator}Therefore, Nora recalibrated the dial.");
        assert_eq!(
            links(&read(&cross), &cross),
            [(
                PropositionLinkKind::Cause,
                "failed",
                "recalibrated",
                "Therefore"
            )],
            "{cross}"
        );
    }
    for (cue, punctuation) in [("Thus", ","), ("This is why", "")] {
        let cross =
            format!("The battery failed.\n\n{cue}{punctuation} Nora recalibrated the dial.");
        let link = (PropositionLinkKind::Cause, "failed", "recalibrated", cue);
        assert!(links(&read(&cross), &cross).contains(&link), "{cue}");
    }
    assert_no_link(
        "The battery did not fail. Thus, Nora recalibrated the dial.",
        PropositionLinkKind::Cause,
    );
    assert!(
        read("Nora did not recalibrate the dial because the switch failed.")
            .proposition_links
            .is_empty()
    );
}

#[test]
fn distinguishes_enabling_and_prevention_from_an_asserted_result() {
    use PropositionLinkKind::{Enables, Prevents};
    let participial = "The storm struck, enabling Nora to escape. The guard locked the gate, preventing Dev from leaving.";
    let finite = "The storm enabled Nora to escape. The guard prevented Dev from leaving.";
    for (text, expected) in [
        (
            participial,
            [
                (Enables, "struck", "escape", "enabling"),
                (Prevents, "locked", "leaving", "preventing"),
            ],
        ),
        (
            finite,
            [
                (Enables, "enabled", "escape", "enabled"),
                (Prevents, "prevented", "leaving", "prevented"),
            ],
        ),
    ] {
        let doc = read(text);
        for want in expected {
            let link = links(&doc, text).into_iter().find(|l| l.0 == want.0);
            assert_eq!(link, Some(want), "{text}");
            assert_eq!(
                predicate(&doc, text, want.2).factuality,
                Factuality::Embedded,
                "{text}"
            );
        }
    }
    assert_eq!(
        predicate(&read(participial), participial, "struck").factuality,
        Factuality::Asserted
    );
    for text in [
        "The guard did not lock the gate, preventing Dev from leaving.",
        "The gate did not prevent Dev from leaving.",
    ] {
        assert_no_link(text, Prevents);
    }
}

#[test]
fn marks_past_conditional_constructions_without_inverting_their_truth() {
    for (text, words, factuality) in [
        (
            "If Nora had opened the gate, Dev would have escaped.",
            &["opened", "escaped"][..],
            Factuality::Counterfactual,
        ),
        (
            "If Nora had a key, Dev would open the gate.",
            &["had", "open"],
            Factuality::Hypothetical,
        ),
        (
            "If Nora had opened the gate, Dev would have a key.",
            &["opened"],
            Factuality::Hypothetical,
        ),
    ] {
        let doc = read(text);
        for word in words {
            assert_eq!(
                predicate(&doc, text, word).factuality,
                factuality,
                "{text}: {word}"
            );
        }
    }
}

#[test]
fn records_stated_time_bounds_on_the_predicate_they_qualify() {
    let text = "Since 1902, Nora was queen. Nora was queen until 1910. Nora was queen after 1910.";
    let doc = read(text);
    let bounds: Vec<_> = doc
        .propositions
        .iter()
        .flat_map(|p| {
            p.qualifiers.iter().filter_map(|q| {
                matches!(
                    q.kind,
                    PropositionQualifierKind::AppliesFrom | PropositionQualifierKind::AppliesUntil
                )
                .then_some((q.kind, source(text, q.cue)))
            })
        })
        .collect();
    assert_eq!(
        bounds,
        [
            (PropositionQualifierKind::AppliesFrom, "Since 1902"),
            (PropositionQualifierKind::AppliesUntil, "until 1910"),
        ]
    );
}

#[test]
fn attributes_quoted_propositions_and_preserves_revision_local_spans() {
    let text = "🦊. “I will reknurl it,” said Selma.";
    let options = Options {
        cast: vec![CastMember {
            id: "technician".into(),
            aliases: vec!["Selma".into()],
        }],
        ..Options::default()
    };
    let mut series = Series::new(options);
    let position = ChapterPosition {
        book: 1,
        chapter: 1,
    };
    assert!(series.update_chapter(position, 1, text).unwrap());
    let doc = series.chapter(position).unwrap();
    let spoken = predicate(doc, text, "reknurl");
    assert_eq!(spoken.factuality, Factuality::Reported);
    assert_eq!(spoken.speaker.as_deref(), Some("technician"));
    assert_eq!(spoken.arguments[0].entity.as_deref(), Some("technician"));
    assert_eq!(source(text, spoken.arguments[0].span), "I");
    assert!(source(text, spoken.utterance.unwrap()).contains("I will reknurl it"));
    let speech = predicate(doc, text, "said");
    assert!(doc
        .proposition_links
        .iter()
        .any(|p| p.kind == PropositionLinkKind::Content
            && p.from == speech.predicate
            && p.to == spoken.predicate));
    assert!(!series.update_chapter(position, 1, text).unwrap());
    let revised = "Selma tightened the valve.";
    assert!(series.update_chapter(position, 2, revised).unwrap());
    let doc = series.chapter(position).unwrap();
    assert_eq!(doc.propositions.len(), 1);
    assert!(doc.proposition_links.is_empty());
    assert_eq!(
        predicate(doc, revised, "tightened").arguments[0]
            .entity
            .as_deref(),
        Some("technician")
    );
}

#[test]
fn sentence_budget_keeps_proposition_spans_bounded() {
    for (tokens, expected) in [(255, true), (256, true), (257, false)] {
        let text = format!("Nora reknurled {}x.", "x ".repeat(tokens - 4));
        assert_eq!(
            !read(&text).propositions.is_empty(),
            expected,
            "{tokens} tokens"
        );
    }
}

#[test]
fn grounds_object_control_coordination_and_relative_gaps() {
    let text = "Nora and Dev persuaded the new guard to inspect the hinge and the latch. The brass valve that Nora tightened failed at noon. The apprentice was ordered to paint the shutters. Nora checked the chain and tightened the clamp.";
    let doc = read(text);
    assert!(has(&doc, text, "persuaded", SemanticRole::Agent, "Nora"));
    assert!(has(&doc, text, "persuaded", SemanticRole::Agent, "Dev"));
    assert!(has(
        &doc,
        text,
        "persuaded",
        SemanticRole::Patient,
        "the new guard"
    ));
    assert!(has(
        &doc,
        text,
        "inspect",
        SemanticRole::Agent,
        "the new guard"
    ));
    assert!(has(&doc, text, "inspect", SemanticRole::Theme, "the hinge"));
    assert!(has(&doc, text, "inspect", SemanticRole::Theme, "the latch"));
    assert_eq!(
        predicate(&doc, text, "inspect").factuality,
        Factuality::Embedded
    );
    assert!(has(
        &doc,
        text,
        "tightened",
        SemanticRole::Theme,
        "The brass valve"
    ));
    assert!(has(
        &doc,
        text,
        "failed",
        SemanticRole::Agent,
        "The brass valve"
    ));
    assert!(has(
        &doc,
        text,
        "ordered",
        SemanticRole::Patient,
        "The apprentice"
    ));
    assert!(has(
        &doc,
        text,
        "paint",
        SemanticRole::Agent,
        "The apprentice"
    ));
    let coordinated = doc
        .propositions
        .iter()
        .rfind(|p| source(text, p.predicate) == "tightened")
        .unwrap();
    assert!(coordinated
        .arguments
        .iter()
        .any(|a| a.role == SemanticRole::Agent
            && a.entity.as_deref() == Some("nora")
            && a.span[1] < coordinated.span[0]));
}

#[test]
fn extracts_only_named_prior_result_and_phase_evidence() {
    let text = "The fan was silent. The valve changed from closed to open at noon. Nora changed the other valve from active to idle. The motor became noisy. The motor was no longer noisy. Nora stopped inspecting the pump. The valve might become jammed. The valve remained open.";
    let doc = read(text);
    let changed = predicate(&doc, text, "changed");
    let roles = |p: &Proposition, role| {
        p.arguments
            .iter()
            .filter(|a| a.role == role)
            .map(|a| source(text, a.span))
            .collect::<Vec<_>>()
    };
    assert_eq!(changed.kind, PropositionKind::StateChange);
    assert_eq!(roles(changed, SemanticRole::Source), ["closed"]);
    assert_eq!(roles(changed, SemanticRole::State), ["open"]);
    assert_eq!(roles(changed, SemanticRole::Time), ["at noon"]);
    let active = doc
        .propositions
        .iter()
        .filter(|p| source(text, p.predicate) == "changed")
        .nth(1)
        .unwrap();
    assert_eq!(roles(active, SemanticRole::Patient), ["the other valve"]);
    let onset = predicate(&doc, text, "became");
    assert!(roles(onset, SemanticRole::Source).is_empty());
    assert_eq!(roles(onset, SemanticRole::State), ["noisy"]);
    let ended = doc
        .propositions
        .iter()
        .find(|p| p.kind == PropositionKind::StateChange && source(text, p.predicate) == "was")
        .unwrap();
    assert_eq!(roles(ended, SemanticRole::Source), ["noisy"]);
    assert!(roles(ended, SemanticRole::State).is_empty());
    assert_eq!(
        ended.state_key(text, SemanticRole::Source),
        onset.state_key(text, SemanticRole::State)
    );
    assert_eq!(
        roles(predicate(&doc, text, "stopped"), SemanticRole::Source),
        ["inspecting the pump"]
    );
    assert_eq!(predicate(&doc, text, "become").modality, Modality::Possible);
    assert_ne!(
        predicate(&doc, text, "remained").kind,
        PropositionKind::StateChange
    );
}

#[test]
fn distinguishes_temporal_phrases_and_overt_relative_order() {
    let text = "At dawn, Nora inspected the pump in the shed. Two hours earlier, Dev opened the shed. Later, Dev, after breakfast, recorded the reading until noon.\n\nEarlier, Nora closed the gate.";
    let doc = read(text);
    for (verb, role, phrase) in [
        ("inspected", SemanticRole::Time, "At dawn"),
        ("inspected", SemanticRole::Location, "in the shed"),
        ("recorded", SemanticRole::Time, "until noon"),
        ("recorded", SemanticRole::Time, "after breakfast"),
    ] {
        assert!(has(&doc, text, verb, role, phrase), "{verb}: {phrase}");
    }
    assert_eq!(
        links(&doc, text),
        [
            (
                PropositionLinkKind::Before,
                "opened",
                "inspected",
                "Two hours earlier"
            ),
            (PropositionLinkKind::Before, "opened", "recorded", "Later"),
        ]
    );
}

#[test]
fn separates_semicolon_then_from_the_following_clause() {
    let text = "Alice went to London; then Robert went to Paris.";
    let doc = read(text);
    let [left, right] = doc.propositions.as_slice() else {
        panic!("expected two propositions");
    };
    let [link] = doc.proposition_links.as_slice() else {
        panic!("expected one sequencing link");
    };
    assert_eq!(
        (link.kind, link.from, link.to),
        (PropositionLinkKind::Before, left.predicate, right.predicate)
    );
    assert_eq!(source(text, link.cue), "then");
    assert_eq!(source(text, right.span), "Robert went to Paris");
    assert!(right
        .arguments
        .iter()
        .any(|a| a.role == SemanticRole::Time && a.span == link.cue));
    assert_eq!(doc.events.len(), 2);
    for (legacy, proposition) in doc.events.iter().zip(&doc.propositions) {
        assert_eq!(source(text, legacy.trigger), "went to");
        assert_eq!(source(text, proposition.predicate), "went");
        assert_eq!(legacy.trigger[0], proposition.predicate[0]);
    }
    for text in [
        "Alice went to London; Robert went to Paris.",
        "Alice went to London and Robert went to Paris; then Dev repaired the pump.",
        "“Alice went to London”; then Robert went to Paris.",
    ] {
        assert_no_link(text, PropositionLinkKind::Before);
    }
}

#[test]
fn temporal_links_preserve_the_endpoints_assertion_context() {
    let text = "“Alice did not go to London; and then Robert might go to Paris,” said Nora.";
    let doc = read(text);
    let link = doc
        .proposition_links
        .iter()
        .find(|l| l.kind == PropositionLinkKind::Before)
        .unwrap();
    assert_eq!(source(text, link.cue), "and then");
    for (anchor, polarity, modality) in [
        (link.from, Polarity::Denied, Modality::Actual),
        (link.to, Polarity::Asserted, Modality::Possible),
    ] {
        let endpoint = doc
            .propositions
            .iter()
            .find(|p| p.predicate == anchor)
            .unwrap();
        assert_eq!(
            (endpoint.factuality, endpoint.modality, endpoint.polarity),
            (Factuality::Reported, modality, polarity)
        );
        assert_eq!(endpoint.speaker.as_deref(), Some("nora"));
    }
}

#[test]
fn links_only_grounded_relative_order_across_passages() {
    for (text, from, to, cue) in [
        (
            "The alarm rang.\n\nTwo hours earlier, Nora might have closed the hatch.",
            "closed",
            "rang",
            "Two hours earlier",
        ),
        (
            "Nora replaced the latch.\n\nThe following day, Robert inspected the hinge.",
            "replaced",
            "inspected",
            "The following day",
        ),
        (
            "Nora replaced the latch.\n\nLater that day, Robert inspected the hinge.",
            "replaced",
            "inspected",
            "Later that day",
        ),
        (
            "Nora replaced the latch.\n\nBefore that, Robert inspected the hinge.",
            "inspected",
            "replaced",
            "Before that",
        ),
    ] {
        let doc = read(text);
        assert_eq!(
            links(&doc, text),
            [(PropositionLinkKind::Before, from, to, cue)],
            "{text}"
        );
        if cue == "Two hours earlier" {
            let endpoint = predicate(&doc, text, from);
            assert_eq!(
                (endpoint.factuality, endpoint.modality),
                (Factuality::Asserted, Modality::Possible)
            );
        }
    }
    for text in [
        "The alarm rang and the floor shook.\n\nTwo hours later, Nora opened the hatch.",
        "The alarm might ring.\n\nTwo hours later, Nora opened the hatch.",
        "The alarm rang.\n\nTwo hours ago, Nora opened the hatch.",
        "The alarm rang.\n\n0 hours later, Nora opened the hatch.",
        "The alarm rang.\n\nEarlier, Nora opened the hatch.",
    ] {
        assert_no_link(text, PropositionLinkKind::Before);
    }
}

#[test]
fn compares_disjoint_calendar_anchors_without_using_source_order() {
    for (text, from, to, first_cue, second_cue) in [
        (
            "In 1904, Alice went to London.\n\nOn 1901-03-04, Robert arrived.",
            "arrived",
            "went",
            "In 1904",
            "On 1901-03-04",
        ),
        (
            "On 2000-02-29, Nora opened the gate.\n\nDev inspected the gate on 2000-03-01.",
            "opened",
            "inspected",
            "On 2000-02-29",
            "on 2000-03-01",
        ),
        (
            "The valve changed from closed to open in 1901.\n\nIn 1904, Dev inspected the valve.",
            "changed",
            "inspected",
            "in 1901",
            "In 1904",
        ),
    ] {
        let doc = read(text);
        assert_eq!(
            links(&doc, text),
            [(PropositionLinkKind::Before, from, to, second_cue)],
            "{text}"
        );
        for (p, cue) in doc.propositions.iter().zip([first_cue, second_cue]) {
            assert!(
                p.arguments
                    .iter()
                    .any(|a| a.role == SemanticRole::Time && source(text, a.span) == cue),
                "{text}: {cue}"
            );
        }
    }
    for text in [
        "At dawn, Nora opened the gate.\n\nAt dusk, Dev inspected the gate.",
        "In 1901, Nora opened the gate.\n\nIn 1901, Dev inspected the gate.",
        "In 1901, Nora opened the gate.\n\nOn 1901-03-04, Dev inspected the gate.",
        "In 1899, Nora opened the gate.\n\nDev inspected the gate on 1900-02-29.",
        "In 1901, Nora might have opened the gate.\n\nIn 1904, Dev inspected the gate.",
        "The gate was open in 1901 until 1904.\n\nIn 1903, Dev inspected the gate.",
    ] {
        assert_no_link(text, PropositionLinkKind::Before);
    }
}

#[test]
fn retains_calendar_evidence_alongside_a_sequence_cue() {
    let text = "Nora inspected the gate; then in 1901 Robert opened it.\n\nOn 1903-01-01 Dev repaired the latch.";
    let doc = read(text);
    assert!(has(&doc, text, "opened", SemanticRole::Time, "in 1901"));
    assert_eq!(
        links(&doc, text),
        [
            (PropositionLinkKind::Before, "inspected", "opened", "then"),
            (
                PropositionLinkKind::Before,
                "opened",
                "repaired",
                "On 1903-01-01"
            ),
        ]
    );
}

#[test]
fn normalizes_role_equivalent_paraphrases_without_merging_occurrences() {
    let text = "Riva told Dev that Nora sealed the latch. Dev learned that the latch was sealed by Nora. Dev thought that Nora did not seal the latch. Nora sealed a latch.";
    let doc = read(text);
    let children: Vec<_> = doc
        .propositions
        .iter()
        .filter(|p| ["seal", "sealed"].contains(&source(text, p.predicate)))
        .collect();
    assert_eq!(children.len(), 4);
    let first = children[0].canonical_key(text).unwrap();
    assert_eq!(
        children[1].canonical_key(text).as_deref(),
        Some(first.as_str())
    );
    assert_eq!(
        children[2].canonical_key(text).as_deref(),
        Some(first.as_str())
    );
    assert_eq!(children[2].polarity, Polarity::Denied);
    assert_eq!(children[1].factuality, Factuality::Embedded);
    assert!(children[3].canonical_key(text).is_none());
    assert_eq!(
        doc.proposition_links
            .iter()
            .filter(|l| l.kind == PropositionLinkKind::Content)
            .count(),
        3
    );

    let text = "Nora tapped the box. Nora taped the box.";
    let doc = read(text);
    assert_ne!(
        predicate(&doc, text, "tapped").canonical_key(text),
        predicate(&doc, text, "taped").canonical_key(text)
    );
}

#[test]
fn preserves_reflexive_and_question_argument_sources() {
    let text = "Nora promised to defend herself. Whom did Nora call? Where did Dev repair the kit?";
    let doc = read(text);
    let a = |word, role| {
        predicate(&doc, text, word)
            .arguments
            .iter()
            .find(|a| a.role == role)
            .unwrap()
    };
    let reflexive = a("defend", SemanticRole::Theme);
    assert_eq!(source(text, reflexive.span), "herself");
    assert_eq!(reflexive.entity.as_deref(), Some("nora"));
    assert_eq!(source(text, a("call", SemanticRole::Theme).span), "Whom");
    assert_eq!(
        source(text, a("repair", SemanticRole::Location).span),
        "Where"
    );
    assert_eq!(
        predicate(&doc, text, "repair").factuality,
        Factuality::Question
    );
}

#[test]
fn requires_an_unambiguous_previous_assertion_for_anaphoric_cause() {
    let text = "The light faded. Because of this, Nora reset the timer. The bell rang and the floor rattled. For that reason, Nora opened the hatch.";
    let doc = read(text);
    let causes: Vec<_> = links(&doc, text)
        .into_iter()
        .filter(|l| l.0 == PropositionLinkKind::Cause)
        .collect();
    assert_eq!(
        causes,
        [(
            PropositionLinkKind::Cause,
            "faded",
            "reset",
            "Because of this"
        )]
    );
}

#[test]
fn preserves_epistemic_hedges_with_exact_subject_spans() {
    let text = "Maybe Ilya mended the bell. He probably replaced the clapper. Perhaps the wind opened the gate.";
    let doc = read(text);
    for verb in ["mended", "replaced", "opened"] {
        assert_eq!(predicate(&doc, text, verb).modality, Modality::Possible);
    }
    let subject = &predicate(&doc, text, "mended").arguments[0];
    assert_eq!(source(text, subject.span), "Ilya");
    assert_eq!(subject.entity.as_deref(), Some("ilya"));
}

#[test]
fn adjectival_ed_words_are_not_predicates_but_participles_still_are() {
    for (text, verb) in [
        ("The old wicked witch cursed the king.", "cursed"),
        ("The tired men rested.", "rested"),
    ] {
        let doc = read(text);
        let predicates: Vec<_> = doc
            .propositions
            .iter()
            .map(|p| source(text, p.predicate))
            .collect();
        assert_eq!(predicates, [verb], "{text}");
    }
}
