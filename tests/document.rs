use narrative_graph::{
    analyze_document, extract_candidate_triples, ChapterPosition, DialogueLine, EventKind, Gender,
    Options, Polarity, RelationshipState, Series, TripleCandidate, WORTH_QUOTING,
};

fn claimed(claims: &[TripleCandidate], [subject, relation, object]: [&str; 3]) -> bool {
    claims
        .iter()
        .any(|c| c.subject == subject && c.relation == relation && c.object == object)
}

#[test]
fn dialogue_attribution_bar_checks_both_chances() {
    let mut line = DialogueLine {
        speaker: None,
        listener: None,
        span: [0, 0],
        spoken_spans: Vec::new(),
        tag_span: None,
        supplied: false,
        confidence: None,
        listener_confidence: None,
        possible_speakers: Vec::new(),
    };
    assert!(line.is_surely_attributed());
    for (chance, sure) in [(0.84, false), (0.85, true), (0.86, true)] {
        line.confidence = Some(chance);
        assert_eq!(line.is_surely_attributed(), sure, "speaker {chance}");
    }
    line.confidence = None;
    for (chance, sure) in [(0.84, false), (0.85, true), (0.86, true)] {
        line.listener_confidence = Some(chance);
        assert_eq!(line.is_surely_attributed(), sure, "listener {chance}");
    }
    line.confidence = Some(0.84);
    line.listener_confidence = Some(0.86);
    assert!(!line.is_surely_attributed());
}

#[test]
fn character_profiles_reject_common_nouns_but_keep_names_and_role_descriptions() {
    for (text, present, absent) in [
        (
            "About books. About books, Jane met Lydia. Jane wrote about books, and the story was about a book about people.",
            ["jane", "lydia"],
            &["about", "books"][..],
        ),
        (
            "Wife met Husband. Wife returned home. Husband returned home.",
            ["wife", "husband"],
            &[],
        ),
    ] {
        let document = analyze_document(text, &Options::default()).unwrap();
        let ids: Vec<_> = document
            .characters
            .iter()
            .map(|profile| profile.id.as_str())
            .collect();
        for id in present {
            assert!(ids.contains(&id), "{text}: {ids:?}");
        }
        for id in absent {
            assert!(!ids.contains(id), "{text}: {ids:?}");
        }
    }
}

/// Who a line is spoken to, unless that is only a guess.
fn surely_heard(line: &DialogueLine) -> Option<&str> {
    let sure = line
        .listener_confidence
        .is_some_and(|chance| chance >= WORTH_QUOTING);
    line.listener.as_deref().filter(|_| sure)
}

#[test]
fn dialogue_counts_complete_utterances_with_exact_source_spans() {
    let text = concat!(
        "“Marco, follow me.\nWe’re late 🦊,” said Nora. “Nora, wait,” said Marco.\n\n",
        "“Hurry,” said Nora to Marco, “or we'll miss it.”\n\n",
        "Nora read “The Times” yesterday.\n\n",
        "The room fell quiet.\n\n",
        "Someone asked, “What happened?”",
    );
    let doc = analyze_document(text, &Options::default()).unwrap();
    let lines = &doc.dialogue.lines;
    assert_eq!(lines.len(), 4, "{lines:?}");
    let source = |[start, end]: [usize; 2]| &text[start..end];
    assert_eq!(
        lines
            .iter()
            .map(|line| (line.speaker.as_deref(), surely_heard(line)))
            .collect::<Vec<_>>(),
        [
            (Some("nora"), Some("marco")),
            (Some("marco"), Some("nora")),
            (Some("nora"), Some("marco")),
            (None, None),
        ]
    );
    assert_eq!(source(lines[0].span), "“Marco, follow me.\nWe’re late 🦊,”");
    assert_eq!(lines[0].spoken_spans, [lines[0].span]);
    assert_eq!(source(lines[1].span), "“Nora, wait,”");
    assert_eq!(
        lines[2]
            .spoken_spans
            .iter()
            .copied()
            .map(source)
            .collect::<Vec<_>>(),
        ["“Hurry,”", "“or we'll miss it.”"]
    );
    assert_eq!(source(lines[3].span), "“What happened?”");
    assert_eq!(doc.dialogue.unattributed, 1);
}

#[test]
fn dialogue_keeps_repeated_and_partially_attributed_turns() {
    let text = concat!(
        "\"Can you stay?\" asked Nora.\n",
        "\"Yes,\" said Marco.\n",
        "\"Good.\"\n",
        "\"Thank you.\"\n",
        "Night fell.\n",
        "The room fell quiet.\n",
        "\"Enough,\" said Elena.",
    );
    let dialogue = analyze_document(text, &Options::default())
        .unwrap()
        .dialogue;
    assert_eq!(
        dialogue
            .lines
            .iter()
            .take(4)
            .map(|line| (line.speaker.as_deref(), line.listener.as_deref()))
            .collect::<Vec<_>>(),
        [
            (Some("nora"), Some("marco")),
            (Some("marco"), Some("nora")),
            (Some("nora"), Some("marco")),
            (Some("marco"), Some("nora")),
        ]
    );
    assert_eq!(dialogue.lines[4].speaker.as_deref(), Some("elena"));
    assert_eq!(surely_heard(&dialogue.lines[4]), None);
    assert!(dialogue
        .lines
        .windows(2)
        .all(|pair| pair[0].span[1] <= pair[1].span[0]));
}

#[test]
fn a_caller_alias_can_identify_a_listener_who_only_appears_in_speech() {
    let opts = Options {
        aliases: [
            ("Dev".into(), "devon".into()),
            ("Elena".into(), "captain".into()),
        ]
        .into(),
        ..Options::default()
    };
    let doc = analyze_document("“Dev!” cried Elena.", &opts).unwrap();
    assert_eq!(doc.dialogue.lines.len(), 1);
    let line = &doc.dialogue.lines[0];
    assert_eq!(line.speaker.as_deref(), Some("captain"));
    assert_eq!(line.listener.as_deref(), Some("devon"));
    assert_eq!(doc.dialogue.unattributed, 0);
}

#[test]
fn named_aliases_and_gender_cues_feed_every_relation_rule() {
    let text = concat!(
        "Fitzwilliam Darcy said he would stay. Mrs. Bennet waved at Mr. Darcy. ",
        "Darcy waited. Outside, the snow fell. He mentored Nora. ",
        "Mrs. Bennet told Mr. Darcy that she knew Dev.",
    );
    let document = analyze_document(text, &Options::default()).unwrap();
    let darcy = document
        .characters
        .iter()
        .find(|p| p.id == "fitzwilliam_darcy")
        .unwrap();
    assert_eq!(darcy.gender, Some(Gender::Masculine));
    for alias in ["Fitzwilliam Darcy", "Mr. Darcy", "Darcy"] {
        assert!(darcy.aliases.iter().any(|a| a == alias), "{darcy:?}");
    }
    let claims = &document.analysis.candidates;
    assert!(
        claims.iter().any(|c| c.subject == darcy.id
            && c.relation == "mentors"
            && c.object == "nora"
            && &text[c.span[0]..c.span[1]] == "He mentored Nora"),
        "{claims:?}"
    );
    assert!(
        claimed(claims, ["mrs_bennet", "knows", "dev"]),
        "{claims:?}"
    );
}

#[test]
fn a_chapter_heading_cannot_replace_a_character_name() {
    let text = "Chapter IX\n\nEmma said she would attend. Emma met Nora.";
    let claims = extract_candidate_triples(text, &Options::default()).unwrap();
    assert!(
        claims
            .iter()
            .any(|c| c.subject == "emma" && c.relation == "meets"),
        "{claims:?}"
    );
}

#[test]
fn a_surname_cannot_merge_an_unconfirmed_family_member() {
    let text =
        "Miss Pross read. Solomon Pross arrived. Miss Pross met Nora. Solomon Pross knew Dev.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let claims = &doc.analysis.candidates;
    for claim in [
        ["miss_pross", "meets", "nora"],
        ["solomon_pross", "knows", "dev"],
    ] {
        assert!(claimed(claims, claim), "{claim:?}: {claims:?}");
    }
}

#[test]
fn explicit_descriptions_and_family_links_resolve_original_surface_spans() {
    let text = concat!(
        "Élodie met the old man. Her sister mentored Dev. ",
        "Mr. Hale, the old man, waved. Élodie said she would come. Nora is Élodie’s sister. ",
        "Élodie phoned her sister. The old man married Cass.",
    );
    let document = analyze_document(text, &Options::default()).unwrap();
    let claims = &document.analysis.candidates;
    for (subject, relation, object, source) in [
        ("mr_hale", "meets", "élodie", "Élodie met the old man"),
        ("nora", "mentors", "dev", "Her sister mentored Dev"),
        ("élodie", "contacts", "nora", "Élodie phoned her sister"),
        ("cass", "spouse_of", "mr_hale", "The old man married Cass"),
    ] {
        assert!(
            claims.iter().any(|c| c.subject == subject
                && c.relation == relation
                && c.object == object
                && &text[c.span[0]..c.span[1]] == source),
            "{claims:?}"
        );
    }
    let nora = document.characters.iter().find(|p| p.id == "nora").unwrap();
    assert_eq!(nora.gender, Some(Gender::Feminine));
    assert!(nora
        .family
        .iter()
        .any(|f| f.role == "sister" && f.relative == "élodie"));
}

#[test]
fn a_nested_family_description_follows_only_supported_links() {
    let text = "Nora is Mrs. Shaw's sister. Mrs. Shaw waved. The sister of her sister met Dev.";
    let claims = extract_candidate_triples(text, &Options::default()).unwrap();
    assert!(claimed(&claims, ["dev", "meets", "mrs_shaw"]), "{claims:?}");
    let ambiguous = "Nora is Mrs. Shaw's sister. Elena is Nora's sister. Mrs. Shaw waved. The sister of her sister met Dev.";
    let claims = extract_candidate_triples(ambiguous, &Options::default()).unwrap();
    assert!(claims.iter().all(|c| c.relation != "meets"), "{claims:?}");
}

#[test]
fn a_plural_family_statement_identifies_both_relatives() {
    let text = "Nora and Elena are sisters. Elena called. Her sister trained Dev.";
    let document = analyze_document(text, &Options::default()).unwrap();
    let elena = document
        .characters
        .iter()
        .find(|p| p.id == "elena")
        .unwrap();
    assert_eq!(elena.gender, Some(Gender::Feminine));
    assert!(elena
        .family
        .iter()
        .any(|f| f.relative == "nora" && f.role == "sister"));
    assert!(document
        .analysis
        .candidates
        .iter()
        .any(|c| c.subject == "nora" && c.object == "dev"));
}

#[test]
fn the_dialogue_vote_names_the_narrator_and_keeps_that_name_as_an_alias() {
    let address = concat!(
        "\"Wren, come,\" said Nora.\n",
        "\"Yes,\" I said.\n",
        "\"Wren, wait,\" said Nora.\n",
        "\"Fine,\" I replied.\n",
        "\"Wren, stay,\" said Nora.\n",
    );
    let document = analyze_document(address, &Options::default()).unwrap();
    let wren = document.characters.iter().find(|p| p.id == "wren").unwrap();
    assert_eq!(wren.aliases, ["Wren"]);
    let text = format!("{address}I met Dev.");
    let claims = extract_candidate_triples(&text, &Options::default()).unwrap();
    assert!(claimed(&claims, ["dev", "meets", "wren"]), "{claims:?}");
}

#[test]
fn an_interjection_is_not_the_storytellers_name() {
    let text = concat!(
        "\"Is it far?\" I asked.\n",
        "\"Ay, sir,\" said Nora.\n",
        "\"And steep?\" I asked.\n",
        "\"Ay, sir,\" said Nora.\n",
        "\"And cold?\" I asked.\n",
        "\"Ay, sir,\" said Nora.\n",
        "\"Then I must go,\" I said.\n",
        "\"Ay, sir,\" said Nora.\n",
    );
    let document = analyze_document(text, &Options::default()).unwrap();
    assert!(document.characters.iter().all(|p| p.id != "ay"));
    let lines = &document.dialogue.lines;
    assert_eq!(lines.len(), 8);
    for (line, speaker) in lines.iter().zip([None, Some("nora")].iter().cycle()) {
        assert_eq!(line.speaker.as_deref(), *speaker);
    }
}

#[test]
fn calibrated_thresholds_use_labeled_observations_and_skip_unsupported_rules() {
    let document =
        analyze_document("Nora met Dev. Nora mentored Dev.", &Options::default()).unwrap();
    let estimated = document
        .timeline
        .iter()
        .find(|f| f.candidate.relation == "meets")
        .unwrap();
    let score = estimated.calibrated_confidence.unwrap();
    assert_eq!(
        document
            .facts_at_least(score - f32::EPSILON)
            .unwrap()
            .count(),
        1
    );
    assert_eq!(document.facts_at_least(score).unwrap().count(), 1);
    assert_eq!(
        document
            .facts_at_least(score + f32::EPSILON)
            .unwrap()
            .count(),
        0
    );
    assert!(document.facts_at_least(f32::NAN).is_err());
}

#[test]
fn ambiguous_mentions_require_a_named_referent_and_preserve_quote_scope() {
    let options = Options::default();
    for text in [
        "Mr. Hale, the old man, sat. Mr. Fox, the old man, left. The old man mentored Dev.",
        "Nora is Mrs. Shaw's sister. Elena is Mrs. Shaw's sister. Mrs. Shaw called. Her sister mentored Dev.",
        "Mr. Hale greeted Mr. Fox. He met Nora.",
        "Mr. Hale left. She mentored Dev.",
        "Mr. Hale said, \"He mentored Dev.\"",
        "If Nora is Mrs. Shaw's sister, say so. Mrs. Shaw called. Her sister mentored Dev.",
        "Nora is not Mrs. Shaw's sister. Mrs. Shaw called. Her sister mentored Dev.",
        "Mr. Shaw watched. The letter was for his daughter, Cass was to write it.",
    ] {
        let claims = extract_candidate_triples(text, &options).unwrap();
        assert!(claims.iter().all(|c| !matches!(c.relation.as_str(), "mentors" | "meets" | "daughter_of")), "{text:?}: {claims:?}");
    }
}

#[test]
fn repeated_nearby_pronouns_cannot_overrule_a_title() {
    let text = format!(
        "Mr. Hale waved. {}Hale arrived. She mentored Dev.",
        "Hale heard she would attend. ".repeat(9)
    );
    let opts = Options {
        aliases: [
            ("Mr Hale".to_string(), "hale".to_string()),
            ("Hale".to_string(), "hale".to_string()),
        ]
        .into(),
        ..Options::default()
    };
    let doc = analyze_document(&text, &opts).unwrap();
    let hale = doc.characters.iter().find(|p| p.id == "hale").unwrap();
    assert_eq!(hale.gender, Some(Gender::Masculine));
    assert!(doc
        .analysis
        .candidates
        .iter()
        .all(|c| c.relation != "mentors"));
}

#[test]
fn a_gazetteer_place_cannot_be_a_personal_pronouns_antecedent() {
    let text = "She preferred Germany because she knew the roads. Nora met her.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert!(
        doc.analysis.candidates.is_empty(),
        "{:?}",
        doc.analysis.candidates
    );
}

#[test]
fn relationship_states_keep_each_observation_in_story_order() {
    let text = concat!(
        "Nora was engaged to Dev. Dev married Nora. Nora is Dev’s widow. ",
        "Nora is Dev's friend. Nora is no longer Dev's friend. Nora is Dev's enemy.",
    );
    let mut options = Options::default();
    options
        .ontology
        .insert("spouse_of".to_string(), "wed".to_string());
    let doc = analyze_document(text, &options).unwrap();
    let states: Vec<_> = doc
        .timeline
        .iter()
        .filter_map(|entry| Some((entry.state?, entry.polarity)))
        .collect();
    assert_eq!(
        states,
        [
            (RelationshipState::Engaged, Polarity::Asserted),
            (RelationshipState::Married, Polarity::Asserted),
            (RelationshipState::Widowed, Polarity::Asserted),
            (RelationshipState::Friends, Polarity::Asserted),
            (RelationshipState::Friends, Polarity::Denied),
            (RelationshipState::Enemies, Polarity::Asserted),
        ]
    );
    assert_eq!(doc.timeline[1].candidate.relation, "wed");
    assert!(doc
        .timeline
        .windows(2)
        .all(|w| w[0].candidate.span < w[1].candidate.span));
    assert!(
        doc.analysis.conflicts.is_empty(),
        "{:?}",
        doc.analysis.conflicts
    );
}

#[test]
fn event_occurrences_use_resolved_actors_targets_and_locations() {
    let text = concat!(
        "Ms. Sol waved. She went to Paris. Her sister is Nora. ",
        "Nora proposed to Dev at the Hollow Alder Diner. Dev dueled Mr. Hale in Paris. ",
        "Mr. Hale died. Mr. Hale did not die in Paris. Did Nora propose to Dev? ",
        "If Nora died, Dev would leave. Nora proposed to Dev that they leave.",
    );
    let doc = analyze_document(text, &Options::default()).unwrap();
    let events: Vec<_> = doc
        .events
        .iter()
        .map(|e| {
            (
                e.kind,
                e.actor.as_str(),
                e.target.as_deref(),
                e.location.as_deref(),
                &text[e.span[0]..e.span[1]],
            )
        })
        .collect();
    assert_eq!(
        events,
        [
            (
                EventKind::Journey,
                "ms_sol",
                None,
                Some("paris"),
                "She went to Paris"
            ),
            (
                EventKind::Proposal,
                "nora",
                Some("dev"),
                Some("hollow_alder_diner"),
                "Nora proposed to Dev at the Hollow Alder Diner"
            ),
            (
                EventKind::Duel,
                "dev",
                Some("mr_hale"),
                Some("paris"),
                "Dev dueled Mr. Hale in Paris"
            ),
            (EventKind::Death, "mr_hale", None, None, "Mr. Hale died"),
        ]
    );
}

#[test]
fn knowledge_links_ground_the_recipient_and_preserve_the_claim() {
    let text = concat!(
        "Ms. Reed waved. Ms. Shaw told her about Dev’s departure. ",
        "Ms. Reed learned that the lights had gone out. Ms. Shaw knows Dev. ",
        "Ms. Reed learned that Dev had gone. Ms. Shaw knows that Dev is away.",
    );
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(doc.knowledge.len(), 4, "{:?}", doc.knowledge);
    let told = &doc.knowledge[0];
    assert_eq!(told.actor, "ms_shaw");
    assert_eq!(told.recipient.as_deref(), Some("ms_reed"));
    assert_eq!(told.topic.as_deref(), Some("dev"));
    assert_eq!(&text[told.content[0]..told.content[1]], "Dev’s departure");
    let learned = &doc.knowledge[1];
    assert_eq!(learned.topic, None);
    assert_eq!(
        &text[learned.content[0]..learned.content[1]],
        "the lights had gone out"
    );
    let claims = &doc.analysis.candidates;
    for claim in [
        ["ms_shaw", "speaks_to", "ms_reed"],
        ["ms_shaw", "told_about", "dev"],
        ["ms_shaw", "knows", "dev"],
        ["ms_reed", "learned_about", "dev"],
        ["ms_shaw", "knows_about", "dev"],
    ] {
        assert!(claimed(claims, claim), "{claim:?}: {claims:?}");
    }
    for text in [
        "Nora did not learn that Dev left.",
        "If Nora learned that Dev left, she would follow.",
        "Did Nora tell Dev about Cass?",
        "Nora told him about Dev.",
        "Everyone knows that Dev left.",
        "Ms. Reed waited. Ms. Shaw and Nora told her about Dev.",
    ] {
        let doc = analyze_document(text, &Options::default()).unwrap();
        assert!(doc.knowledge.is_empty(), "{text:?}: {:?}", doc.knowledge);
    }
    let claims = extract_candidate_triples("Nora knew Dev had left.", &Options::default()).unwrap();
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0].relation, "knows_about");
}

#[test]
fn revising_a_chapter_updates_only_its_evidence_and_keeps_series_ids() {
    let mut series = Series::new(Options {
        aliases: [
            ("Mr Darcy".to_string(), "darcy".to_string()),
            ("Fitzwilliam Darcy".to_string(), "darcy".to_string()),
        ]
        .into(),
        ..Options::default()
    });
    let first = ChapterPosition {
        book: 1,
        chapter: 5,
    };
    let next = ChapterPosition {
        book: 2,
        chapter: 1,
    };
    assert!(series
        .update_chapter(next, 1, "Fitzwilliam Darcy married Nora.")
        .unwrap());
    assert!(series
        .update_chapter(first, 1, "Mr. Darcy married Nora.")
        .unwrap());
    assert!(!series
        .update_chapter(first, 1, "Mr. Darcy married Nora.")
        .unwrap());
    let agg = series.aggregates();
    assert_eq!(agg.len(), 1);
    assert_eq!(agg[0].subject, "darcy");
    assert_eq!(
        agg[0].spans.iter().map(|s| s.position).collect::<Vec<_>>(),
        [first, next]
    );
    assert_eq!(
        series
            .characters()
            .iter()
            .find(|p| p.id == "darcy")
            .unwrap()
            .aliases,
        ["Fitzwilliam Darcy", "Mr. Darcy"]
    );

    assert!(series
        .update_chapter(first, 2, "Mr. Darcy was engaged to Nora.")
        .unwrap());
    assert_eq!(
        series
            .relationship_history("nora", "darcy")
            .map(|(chapter, fact)| (chapter, fact.state.unwrap()))
            .collect::<Vec<_>>(),
        [
            (first, RelationshipState::Engaged),
            (next, RelationshipState::Married)
        ]
    );
    let agg = series.aggregates();
    assert_eq!(
        agg.iter()
            .map(|a| (&*a.relation, a.spans[0].position))
            .collect::<Vec<_>>(),
        [("engaged_to", first), ("spouse_of", next)]
    );
    assert!(series.remove_chapter(next));
    assert!(!series.remove_chapter(next));
    assert_eq!(series.aggregates().len(), 1);
}

#[test]
fn a_name_spaced_with_wide_whitespace_before_i_keeps_its_own_span() {
    let text = "Mary\u{a0}Zoë I went home. Then Mary\u{2003}Zoë I saw.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    for m in &doc.mentions {
        assert!(
            text.is_char_boundary(m.span[0]) && text.is_char_boundary(m.span[1]),
            "{m:?}"
        );
    }
}

#[test]
fn a_bounded_read_is_lossless_and_reuses_equivalent_sections() {
    use narrative_graph::{
        analyze_long_document_in, Context, LongReader, ReadLimits, ResolvedMention,
    };
    use std::sync::{atomic::AtomicBool, Arc};

    let options = Options::default();
    let context = Context::default().with_threads(1);
    let limits = ReadLimits {
        section_bytes: 48,
        max_sections: 12,
    };
    let text = "🪶 Zoë walked home.\n\nMara had a friend.\n\n“Wait,” said Elena. Then Elena left.\n\nElena walked to the river.";
    let mut reader = LongReader::default();
    let fresh = reader.read(text, &options, &context, &[], limits).unwrap();
    assert!(fresh.sections.len() >= 2);
    assert!(!fresh.gaps.is_empty());
    assert_eq!(
        narrative_graph::ReadGap::validate_partial(text, &fresh.gaps),
        Ok(text.len())
    );
    fresh.document.validate_ranges(text).unwrap();
    #[cfg(feature = "json")]
    {
        let wire = serde_json::to_string(&fresh.gaps).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<narrative_graph::ReadGap>>(&wire).unwrap(),
            fresh.gaps
        );
        assert!(serde_json::from_str::<narrative_graph::ReadGap>(
            r#"{"span":[0,1],"reason":"boundary_context","extra":true}"#
        )
        .is_err());
    }
    assert_eq!(fresh.sections[0][0], 0);
    assert_eq!(fresh.sections.last().unwrap()[1], text.len());
    assert!(fresh.sections.windows(2).all(|w| w[0][1] == w[1][0]));
    for &[a, b] in &fresh.sections {
        assert!(a < b && b - a <= limits.section_bytes && text.get(a..b).is_some());
    }
    assert_eq!(fresh.changed, fresh.sections);
    fresh.document.proposition_evidence(text, &[]).unwrap();
    for [a, b] in fresh.document.story.spans() {
        assert!(text.get(a..b).is_some());
    }
    let again = reader.read(text, &options, &context, &[], limits).unwrap();
    assert!(again.changed.is_empty());
    assert_eq!(again.document, fresh.document);
    let seam = fresh.sections[0][1];
    let crossing = context
        .clone()
        .with_resolved_mentions(vec![ResolvedMention {
            span: [seam - 1, seam + 1],
            name: "Mara".into(),
            confidence: 1.0,
        }]);
    assert!(reader.read(text, &options, &crossing, &[], limits).is_err());
    let stopped = context
        .clone()
        .with_cancellation(Arc::new(AtomicBool::new(true)));
    assert!(matches!(
        reader.read(text, &options, &stopped, &[], limits),
        Err(narrative_graph::NarrativeGraphError::Cancelled)
    ));
    assert!(reader
        .read(text, &options, &context, &[], limits)
        .unwrap()
        .changed
        .is_empty());
    let edited = text.replace("river", "riverbank");
    let update = reader
        .read(&edited, &options, &context, &[], limits)
        .unwrap();
    let clean = analyze_long_document_in(&edited, &options, &context, &[], limits).unwrap();
    assert_eq!(update.document, clean.document);
    assert_eq!(update.gaps, clean.gaps);
    assert_eq!(update.changed, [*update.sections.last().unwrap()]);
    let prefix = analyze_long_document_in(
        text,
        &options,
        &context,
        &[],
        ReadLimits {
            max_sections: 1,
            ..limits
        },
    )
    .unwrap();
    assert_eq!(prefix.gaps.last().unwrap().span, [seam, text.len()]);
    assert_eq!(
        narrative_graph::ReadGap::validate_partial(text, &prefix.gaps),
        Ok(seam)
    );
    prefix.document.validate_ranges(&text[..seam]).unwrap();
    assert!(prefix.complete().is_none());
}

#[test]
fn partial_reads_check_the_gap_budget_and_the_unread_suffix() {
    use narrative_graph::{GapKind, ReadGap, ReadLimits};
    let text = "🪶".repeat(ReadLimits::MAX_SECTIONS + 3);
    let mut gaps: Vec<_> = (0..=ReadLimits::MAX_SECTIONS)
        .map(|i| ReadGap {
            span: [4 * i, 4 * (i + 2)],
            reason: GapKind::BoundaryContext,
        })
        .collect();
    for count in [255, 256] {
        assert_eq!(
            ReadGap::validate_partial(&text, &gaps[..count]),
            Ok(text.len())
        );
    }
    assert!(ReadGap::validate_partial(&text, &gaps).is_err());
    assert!(ReadGap::validate_partial(&text, &[]).is_err());
    gaps.truncate(3);
    gaps[2].reason = GapKind::SectionBudget;
    for start in [8, 13] {
        gaps[2].span = [start, text.len()];
        assert!(ReadGap::validate_partial(&text, &gaps).is_err());
    }
    gaps[2].span = [12, text.len()];
    assert_eq!(ReadGap::validate_partial(&text, &gaps), Ok(12));
    gaps.swap(0, 1);
    assert!(ReadGap::validate_partial(&text, &gaps).is_err());
}

#[test]
fn scene_corrections_update_only_their_section_and_reject_crossing_spans_atomically() {
    use narrative_graph::{
        analyze_long_document_in, Context, LongReader, NarrativeGraphError, ReadLimits,
        ResolvedMention,
    };

    let text = "🪶 Zoë waited by the window.\n\nNora met Elena. The old smuggler loved Victor.\n\nÉva closed the shutters.";
    let options = Options::default();
    let limits = ReadLimits {
        section_bytes: 56,
        max_sections: 3,
    };
    let start = text.find("The old smuggler").unwrap();
    let span = [start, start + "The old smuggler".len()];
    let correction = |name: &str, span| {
        Context::default().with_resolved_mentions(vec![ResolvedMention {
            span,
            name: name.into(),
            confidence: 0.75,
        }])
    };
    let mut reader = LongReader::default();
    let first = reader
        .read(text, &options, &correction("Nora", span), &[], limits)
        .unwrap();
    let elena = correction("Elena", span);
    let fresh = analyze_long_document_in(text, &options, &elena, &[], limits).unwrap();
    for (read, subject) in [(&first, "nora"), (&fresh, "elena")] {
        let fact = read
            .document
            .timeline
            .iter()
            .find(|f| f.candidate.relation == "loves")
            .unwrap();
        assert_eq!(fact.candidate.subject, subject);
        let evidence = &fact.evidence.as_ref().unwrap().subject;
        assert_eq!(evidence.span, span);
        assert_eq!(evidence.supplied, Some(0.75));
    }
    let updated = reader.read(text, &options, &elena, &[], limits).unwrap();
    let seam = text.find("Éva").unwrap();
    assert_eq!(updated.changed, [[text.find("Nora").unwrap(), seam]]);
    assert_eq!(updated.document, fresh.document);

    let crossing = [text.find("Victor").unwrap(), seam + "Éva".len()];
    assert_eq!(&text[crossing[0]..crossing[1]], "Victor.\n\nÉva");
    let invalid = correction("Nora", crossing).with_narrator("wren");
    assert_eq!(
        reader
            .read(text, &options, &invalid, &[], limits)
            .unwrap_err(),
        NarrativeGraphError::InvalidEvidenceSpan(crossing)
    );
    let restored = reader.read(text, &options, &elena, &[], limits).unwrap();
    assert!(restored.changed.is_empty());
    assert_eq!(restored.document, fresh.document);

    let renamed = text.replace("Nora", "Lena");
    let update = reader
        .read(&renamed, &options, &elena, &[], limits)
        .unwrap();
    // The third section's bytes are unchanged, but the names learned before it changed.
    assert_eq!(update.changed, fresh.sections[1..]);
    let direct = analyze_long_document_in(&renamed, &options, &elena, &[], limits).unwrap();
    assert_eq!(update.document, direct.document);
}

#[test]
fn section_feedback_observes_the_actual_window_and_rejects_invalid_seam_evidence() {
    use narrative_graph::{
        analyze_long_document_with_feedback, Context, NarrativeGraphError, ReadLimits,
        ResolvedMention,
    };
    let prefix = "🪶. ".to_owned() + &" ".repeat(61);
    let left = "The alarm rang.\n\n";
    let text = format!("{prefix}{left}Two hours earlier, Nora closed the hatch.");
    let cut = prefix.len() + left.len();
    let limits = ReadLimits {
        section_bytes: cut,
        max_sections: 2,
    };
    let opts = Options::default();
    let context = Context::default();
    let mut calls = Vec::new();
    let read = analyze_long_document_with_feedback::<NarrativeGraphError>(
        &text,
        &opts,
        &context,
        &[],
        limits,
        |start, part, _| {
            assert_eq!(part, &text[start..start + part.len()]);
            calls.push([start, start + part.len()]);
            Ok(None)
        },
    )
    .unwrap();
    assert_eq!(read.sections, [[0, cut], [cut, text.len()]]);
    assert_eq!(calls[..2], read.sections);
    assert_eq!(calls.len(), 3);
    assert!(calls[2][0] < cut && cut < calls[2][1]);
    assert_eq!(read.document.proposition_links.len(), 1);
    let error = analyze_long_document_with_feedback::<NarrativeGraphError>(
        &text,
        &opts,
        &context,
        &[],
        limits,
        |start, part, local| {
            if [start, start + part.len()] == calls[2] {
                return Ok(Some(local.clone().with_resolved_mentions(vec![
                    ResolvedMention {
                        span: [0, part.len() + 1],
                        name: "Nora".into(),
                        confidence: 1.0,
                    },
                ])));
            }
            Ok(None)
        },
    )
    .unwrap_err();
    assert!(matches!(error, NarrativeGraphError::InvalidEvidenceSpan(_)));
}

#[test]
fn section_feedback_applies_locally_and_checks_cancellation_before_reading() {
    use narrative_graph::{
        analyze_long_document_with_feedback, Context, NarrativeGraphError, ReadLimits,
        ResolvedMention,
    };
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    let text = "Nora met Elena. The old sailor loved Victor.";
    let trace = "The old sailor";
    let at = text.find(trace).unwrap();
    let limits = ReadLimits::default();
    let opts = Options::default();
    let flag = Arc::new(AtomicBool::new(false));
    let context = Context::default().with_cancellation(flag.clone());
    let read = analyze_long_document_with_feedback::<NarrativeGraphError>(
        text,
        &opts,
        &context,
        &[],
        limits,
        |start, part, local| {
            assert_eq!((start, part), (0, text));
            Ok(Some(local.clone().with_resolved_mentions(vec![
                ResolvedMention {
                    span: [at, at + trace.len()],
                    name: "Nora".into(),
                    confidence: 1.0,
                },
            ])))
        },
    )
    .unwrap();
    assert!(read
        .document
        .timeline
        .iter()
        .any(|f| f.candidate.subject == "nora" && f.candidate.relation == "loves"));
    let result = analyze_long_document_with_feedback::<NarrativeGraphError>(
        text,
        &opts,
        &context,
        &[],
        limits,
        |_, _, _| {
            flag.store(true, Ordering::Release);
            Ok(Some(Context::default()))
        },
    );
    assert_eq!(result, Err(NarrativeGraphError::Cancelled));
}

#[test]
fn section_limits_preserve_unbroken_unicode_and_the_native_ceiling() {
    use narrative_graph::{
        analyze_long_document_in, error::TEXT_LIMIT, section_ranges, Context, ReadLimits,
    };
    let opts = Options::default();
    let context = Context::default().with_threads(1);
    for len in [TEXT_LIMIT - 1, TEXT_LIMIT, TEXT_LIMIT + 1] {
        let mut text = " ".repeat(len - 4);
        text.push('🦊');
        let bounded =
            analyze_long_document_in(&text, &opts, &context, &[], ReadLimits::default()).unwrap();
        let direct = analyze_document(&text, &opts);
        if len <= TEXT_LIMIT {
            assert_eq!(bounded.complete(), Some(direct.unwrap()));
        } else {
            assert!(direct.is_err());
            assert_eq!(bounded.sections.len(), 2);
            assert_eq!(bounded.sections.last().unwrap()[1], len);
        }
    }
    for n in 3..=5 {
        let text = "🐉".repeat(6);
        let parts = section_ranges(
            &text,
            &opts,
            &context,
            &[],
            ReadLimits {
                section_bytes: n,
                max_sections: 6,
            },
        );
        if n < 4 {
            assert!(parts.is_err());
        } else {
            let parts = parts.unwrap();
            assert_eq!(parts.len(), 6);
            assert!(parts.iter().all(|&[a, b]| &text[a..b] == "🐉"));
        }
    }
}

#[test]
fn discovery_retains_competing_names_without_changing_the_read() {
    use narrative_graph::{analyze_with_identities_in, CastMember, Context};
    let text = "Anna Gray met Rita Gray. Gray spoke. She sat down.";
    let opts = Options {
        cast: ["Anna", "Rita"]
            .map(|first| CastMember {
                id: first.to_lowercase(),
                aliases: vec![format!("{first} Gray"), "Gray".into()],
            })
            .to_vec(),
        ..Options::default()
    };
    let read = analyze_with_identities_in(text, &opts, &Context::default()).unwrap();
    assert_eq!(read.document, analyze_document(text, &opts).unwrap());
    let name = read
        .observations
        .iter()
        .find(|m| &text[m.span[0]..m.span[1]] == "Gray")
        .unwrap();
    assert_eq!(name.candidates.len(), 2);
    assert!(read
        .observations
        .iter()
        .any(|m| m.pronoun && &text[m.span[0]..m.span[1]] == "She"));
}

#[test]
fn cast_agreement_preserves_the_nearest_spelling_and_abstains_on_competition() {
    use narrative_graph::{CastReader, Context, PronounShape};
    use std::collections::BTreeMap;
    let context = Context::default();
    let cast = CastReader::new(&[
        "Sergeant Bibot",
        "Bibot",
        "Miro",
        "Miro North",
        "Miro West",
        "Mrs. Bell",
        "Bell",
    ])
    .unwrap();
    let groups: BTreeMap<_, _> = cast.identities().collect();
    assert_eq!(groups["Sergeant Bibot"], "Bibot");
    assert_ne!(groups["Miro North"], groups["Miro"]);
    assert_ne!(groups["Miro West"], groups["Miro"]);
    assert_ne!(groups["Mrs. Bell"], groups["Bell"]);
    let sample = "Miro sat. Bibot waited. He left. Miro came. Sergeant Bibot ate. His hat fell. Bibot sat. He sighed.";
    let hints = cast
        .agreement(&[sample, "“Bibot! She won. She won. She won.”"], &context)
        .unwrap();
    assert_eq!(hints["Bibot"], Some(PronounShape::Masculine));
    assert_eq!(hints["Sergeant Bibot"], hints["Bibot"]);
    assert_eq!(hints["Mrs. Bell"], Some(PronounShape::Feminine));
    let text = "Bibot arrived. Sergeant Bibot paused. She left. He sat. Miro came. She waited.";
    let hints = BTreeMap::from([("Bibot", PronounShape::Feminine)]);
    let result = cast.read(text, &hints, &context).unwrap();
    assert_eq!(
        result.pronouns[0].character.as_deref(),
        Some("Sergeant Bibot")
    );
    assert_eq!(result.pronouns[0].antecedent, Some(result.names[1].span));
    assert!(result.pronouns[1..]
        .iter()
        .all(|link| link.character.is_none()));
    assert!(cast
        .read(
            text,
            &BTreeMap::from([("Unknown", PronounShape::Plural)]),
            &context
        )
        .is_err());
}

#[test]
fn context_groups_require_consistent_full_names_and_prefer_unique_exact_matches() {
    use narrative_graph::{group_mentions, CandidateKind, Context};

    let context = Context::default();
    let kind = CandidateKind::Person;
    let names = [
        "Alice Bea Claire Smith",
        "Alice Bea Smith",
        "Alice Claire Smith",
    ];
    let groups = group_mentions(&names.map(|name| (name, &[][..])), kind, &context).unwrap();
    assert_eq!(groups.len(), 2);

    let names = ["Alice Brown", "Alice Green", "Alice", "Alice"];
    let groups = group_mentions(&names.map(|name| (name, &[][..])), kind, &context).unwrap();
    assert_eq!(groups.len(), 3);
    assert_eq!(groups[2].surfaces, [("Alice".into(), 2)]);

    let mentions: [(&str, &[f64]); 4] = [
        ("Mr. King", &[f64::MAX, 0.0]),
        ("Bob King", &[f64::MIN_POSITIVE, 0.0]),
        ("Robert King", &[0.0, 0.0]),
        ("Mrs. King", &[1.0, 0.0]),
    ];
    let groups = group_mentions(&mentions, kind, &context).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].surfaces.len(), 3);
    assert!(group_mentions(&[("Bob", &[f64::NAN])], kind, &context).is_err());
}
