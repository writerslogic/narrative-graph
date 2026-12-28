use narrative_graph::{analyze_document, MentionKind, Options};

#[test]
fn a_later_identity_revelation_rebinds_the_original_turn_and_its_participant() {
    let first = "“I carried the box,” said Raven.";
    let text = format!("{first}\n\nRaven’s real name was Lina Voss.");
    let old = analyze_document(first, &Options::default()).unwrap();
    let new = analyze_document(&text, &Options::default()).unwrap();
    let previous = &old.dialogue.lines[0];
    let revised = &new.dialogue.lines[0];
    assert_eq!(previous.speaker.as_deref(), Some("raven"));
    assert_eq!(revised.speaker.as_deref(), Some("lina_voss"));
    assert_eq!(revised.spoken_spans, previous.spoken_spans);
    assert_eq!(revised.tag_span, previous.tag_span);
    assert!(new.mentions.iter().any(|m| {
        m.id == "lina_voss" && m.kind == MentionKind::Pronoun && &text[m.span[0]..m.span[1]] == "I"
    }));
    let predicate = new
        .propositions
        .iter()
        .find(|p| &text[p.predicate[0]..p.predicate[1]] == "carried")
        .unwrap();
    assert!(predicate
        .arguments
        .iter()
        .any(|a| a.entity.as_deref() == Some("lina_voss")));
}

#[test]
fn a_shared_surname_does_not_publish_two_people_as_one() {
    let text = format!(
        "Ila Vale shut the gate. “It is over,” said Vale.\n\n{}\n\n         Nora Vale entered the shop. “Let me through,” said Vale.",
        "The lamps outside were already dark. ".repeat(28)
    );
    let document = analyze_document(&text, &Options::default()).unwrap();
    let lines = &document.dialogue.lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].speaker.as_deref(), Some("ila_vale"));
    assert_eq!(lines[1].speaker.as_deref(), Some("nora_vale"));
    for profile in document
        .characters
        .iter()
        .filter(|p| p.id.ends_with("_vale"))
    {
        assert!(!profile.aliases.iter().any(|alias| alias == "Vale"));
    }
}

#[test]
fn a_recurring_title_follows_local_source_mentions() {
    let text = format!(
        "Ila Rowan is the captain. Ila Rowan then entered. “Take the key,” said the captain.\n\n{}\n\n         Mira Fox is the captain. Mira Fox then returned. “Leave the light,” said the captain.",
        "The lights outside had gone dark. ".repeat(26)
    );
    let document = analyze_document(&text, &Options::default()).unwrap();
    let speakers: Vec<_> = document
        .dialogue
        .lines
        .iter()
        .map(|line| line.speaker.as_deref())
        .collect();
    assert_eq!(speakers, [Some("ila_rowan"), Some("mira_fox")]);
}

#[test]
fn reporting_clauses_attach_to_their_own_turn_with_three_participants() {
    let text = concat!(
        "Nora met Emil. When Emil asked, Nora said, “I can wait.”\n\n",
        "“So can I,” Nora added.\n\n",
        "“We need to leave,” said Emil.\n\n",
        "“You both stay,” said Ada.",
    );
    let document = analyze_document(text, &Options::default()).unwrap();
    let speakers: Vec<_> = document
        .dialogue
        .lines
        .iter()
        .map(|line| line.speaker.as_deref())
        .collect();
    assert_eq!(
        speakers,
        [Some("nora"), Some("nora"), Some("emil"), Some("ada")]
    );
    let [a, b] = document.dialogue.lines[0].tag_span.unwrap();
    assert_eq!(&text[a..b], "Nora said");
}

#[test]
fn embedded_speech_keeps_its_own_speaker_and_smallest_source_span() {
    let text = "“Ada said ‘I carried the box.’ She was in a hurry,” said Nora.";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(document.dialogue.lines.len(), 2);
    let outer = &document.dialogue.lines[0];
    let inner = &document.dialogue.lines[1];
    assert_eq!(outer.speaker.as_deref(), Some("nora"));
    assert_eq!(inner.speaker.as_deref(), Some("ada"));
    assert_eq!(&text[inner.span[0]..inner.span[1]], "‘I carried the box.’");
    let predicate = document
        .propositions
        .iter()
        .find(|p| &text[p.predicate[0]..p.predicate[1]] == "carried")
        .unwrap();
    assert_eq!(predicate.speaker.as_deref(), Some("ada"));
    assert_eq!(predicate.utterance, Some(inner.span));
}

#[test]
fn embedded_quote_boundaries_distinguish_apostrophes_and_titles() {
    let text = "Nora called ‘Indian Summer’ the title of her paper. \
                “Ada said ‘I took James’ bag and ran.’ She was in a hurry,” said Nora.";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(document.dialogue.lines.len(), 2);
    let inner = &document.dialogue.lines[1];
    assert_eq!(
        &text[inner.span[0]..inner.span[1]],
        "‘I took James’ bag and ran.’"
    );
    assert_eq!(inner.speaker.as_deref(), Some("ada"));
}

#[test]
fn first_person_in_an_embedded_reporting_clause_uses_the_outer_speaker() {
    let text = "“I said ‘I carried the box.’ Then I went upstairs,” said Nora.";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(document.dialogue.lines.len(), 2);
    assert_eq!(document.dialogue.lines[1].speaker.as_deref(), Some("nora"));
    assert_eq!(
        document.dialogue.lines[1]
            .tag_span
            .map(|[a, b]| &text[a..b]),
        Some("I said")
    );
}

#[test]
fn an_embedded_first_person_report_tracks_its_grounded_outer_report() {
    let text = "Nora quietly said, “I turned to her. ‘Hurry,’ I said.”";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(doc.dialogue.lines.len(), 2);
    for line in &doc.dialogue.lines {
        assert_eq!(line.speaker.as_deref(), Some("nora"));
    }
    assert_eq!(
        doc.dialogue.lines[1].tag_span.map(|[a, b]| &text[a..b]),
        Some("I said")
    );
    let text = "“I turned to her. ‘Hurry,’ I said.”";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert!(doc.dialogue.lines.iter().all(|line| line.speaker.is_none()));
}

#[test]
fn reporting_geometry_keeps_compact_resumption_without_swallowing_independent_turns() {
    let compact = "“Be quiet,” said Nora. “Stay close.”";
    let resumed = analyze_document(compact, &Options::default()).unwrap();
    assert_eq!(resumed.dialogue.lines.len(), 1);
    assert_eq!(resumed.dialogue.lines[0].spoken_spans.len(), 2);

    for text in [
        "“May I come in?” asked Nora. “Please do!”",
        "“I see,” said Nora. Dev checked his bag. “We are ready.”",
        "“The gate is open,” said Nora. “I checked it twice,” said Nora.",
    ] {
        let separate = analyze_document(text, &Options::default()).unwrap();
        assert_eq!(separate.dialogue.lines.len(), 2, "{text}");
        assert!(separate
            .dialogue
            .lines
            .iter()
            .all(|line| line.spoken_spans.len() == 1));
    }
}

#[test]
fn syntactic_resumption_preserves_ellipses_and_exact_fragments() {
    for pause in ["…", "..."] {
        let text = format!("“I was thinking{pause}” Nora said, “perhaps we should wait.”");
        let document = analyze_document(&text, &Options::default()).unwrap();
        let [line] = document.dialogue.lines.as_slice() else {
            panic!("{text}: {:?}", document.dialogue.lines);
        };
        let fragments: Vec<_> = line
            .spoken_spans
            .iter()
            .map(|&[a, b]| &text[a..b])
            .collect();
        assert_eq!(
            fragments,
            [
                format!("“I was thinking{pause}”"),
                "“perhaps we should wait.”".to_string()
            ]
        );
        assert_eq!(line.speaker.as_deref(), Some("nora"));
    }
}

#[test]
fn compact_reports_preserve_source_punctuation_and_suspended_speech() {
    for (left, report, right) in [
        ("“Wait”", ", Nora whispered. ", "“Stay here.”"),
        (
            "“I was thinking…”",
            " Nora said softly. ",
            "“Perhaps we should wait.”",
        ),
    ] {
        let text = format!("{left}{report}{right}");
        let document = analyze_document(&text, &Options::default()).unwrap();
        let [line] = document.dialogue.lines.as_slice() else {
            panic!("{text}: {:?}", document.dialogue.lines);
        };
        let fragments: Vec<_> = line
            .spoken_spans
            .iter()
            .map(|&[a, b]| &text[a..b])
            .collect();
        assert_eq!(fragments, [left, right]);
        assert_eq!(line.speaker.as_deref(), Some("nora"));
    }
}

#[test]
fn completed_reporting_sentences_keep_quotes_separate() {
    for (text, expected) in [
        (
            "“Tell me,” said Nora. She leaned forward and said, “how far did they go?”",
            ["“Tell me,”", "“how far did they go?”"],
        ),
        (
            "“Help!” Nora shouted. “I’ll get a rope!”",
            ["“Help!”", "“I’ll get a rope!”"],
        ),
        (
            "“Where are you going?”, asked Nora. “Into town.”",
            ["“Where are you going?”", "“Into town.”"],
        ),
    ] {
        let doc = analyze_document(text, &Options::default()).unwrap();
        let fragments: Vec<_> = doc
            .dialogue
            .lines
            .iter()
            .map(|line| {
                let &[[a, b]] = line.spoken_spans.as_slice() else {
                    panic!("joined separate quotations in {text}");
                };
                &text[a..b]
            })
            .collect();
        assert_eq!(fragments, expected);
    }
}

#[test]
fn independently_named_speakers_keep_their_fragments() {
    let text = "“Wait,” said Nora, “please stop,” Dev cried.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let actual: Vec<_> = doc
        .dialogue
        .lines
        .iter()
        .map(|line| {
            let &[[a, b]] = line.spoken_spans.as_slice() else {
                panic!("grouped distinct tagged speakers");
            };
            (line.speaker.as_deref(), &text[a..b])
        })
        .collect();
    assert_eq!(
        actual,
        [(Some("nora"), "“Wait,”"), (Some("dev"), "“please stop,”")]
    );
}

#[test]
fn quoted_utterances_have_source_support_beyond_named_tags() {
    for (text, spoken) in [
        ("Without warning, “Really?” she asked.", "“Really?”"),
        ("She said: “I will stay.”", "“I will stay.”"),
    ] {
        let doc = analyze_document(text, &Options::default()).unwrap();
        let [line] = doc.dialogue.lines.as_slice() else {
            panic!("lost quotation in {text}");
        };
        let &[[a, b]] = line.spoken_spans.as_slice() else {
            panic!("unexpected quotation fragments in {text}");
        };
        assert_eq!(&text[a..b], spoken);
    }
}

#[test]
fn a_unique_narrative_subject_can_ground_an_unresolved_pronoun() {
    let text = "Nora entered. She sat down.";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert!(document
        .mentions
        .iter()
        .any(|m| { m.id == "nora" && &text[m.span[0]..m.span[1]] == "She" }));
    let ambiguous = "Nora met Iris. She sat down.";
    let document = analyze_document(ambiguous, &Options::default()).unwrap();
    let doubtful = document
        .mentions
        .iter()
        .find(|m| &ambiguous[m.span[0]..m.span[1]] == "She");
    assert!(
        doubtful.map_or(true, |m| m.confidence.unwrap() < 0.8),
        "{doubtful:?}"
    );
    assert!(document
        .propositions
        .iter()
        .filter(|p| &ambiguous[p.predicate[0]..p.predicate[1]] == "sat")
        .all(|p| p.arguments.iter().all(|a| a.entity.is_none())));
}

#[test]
fn a_chain_of_asserted_aliases_rebinds_the_original_utterance() {
    let first = "“I sealed the jar,” said Kestrel.";
    let continued =
        format!("{first}\n\nWren is also known as Kestrel. Wren’s real name was Lina Voss.");
    let original = analyze_document(first, &Options::default()).unwrap();
    let revised = analyze_document(&continued, &Options::default()).unwrap();
    let line = &revised.dialogue.lines[0];
    assert_eq!(line.speaker.as_deref(), Some("lina_voss"));
    assert_eq!(line.spoken_spans, original.dialogue.lines[0].spoken_spans);
    assert_eq!(line.tag_span, original.dialogue.lines[0].tag_span);
    assert!(revised.propositions.iter().any(|stored| {
        &continued[stored.predicate[0]..stored.predicate[1]] == "sealed"
            && stored
                .arguments
                .iter()
                .any(|a| a.entity.as_deref() == Some("lina_voss"))
    }));
}

#[test]
fn an_alias_cycle_does_not_coalesce_separate_source_names() {
    let text = "“I waited,” said Kestrel.\n\nWren is also known as Kestrel. Kestrel is also known as Wren.";
    let graph = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(graph.dialogue.lines[0].speaker.as_deref(), Some("kestrel"));
    assert!(graph.characters.iter().any(|person| person.id == "wren"));
}

#[test]
fn nearby_narrative_subject_is_evidence_for_an_untagged_turn() {
    let text =
        "Dev spoke to Nora in the morning, and she nodded. Nora was waiting near Dev. “At nine.”";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(document.dialogue.lines[0].speaker.as_deref(), Some("nora"));
}

#[test]
fn asserted_alias_chains_preserve_a_supplied_distinction() {
    let text = "“I waited,” said Kestrel.\n\nWren is also known as Kestrel. Wren’s real name was Lina Voss.";
    let options = Options {
        separate: vec![["Wren".into(), "Kestrel".into()]],
        ..Options::default()
    };
    let document = analyze_document(text, &options).unwrap();
    let mention = |surface| {
        document
            .mentions
            .iter()
            .find_map(|m| (&text[m.span[0]..m.span[1]] == surface).then_some(&m.id))
            .unwrap()
    };
    assert_ne!(mention("Kestrel"), mention("Wren"));
}

#[test]
fn an_unnamed_first_person_speaker_grounds_their_own_actions() {
    let text = "I crossed the kitchen. I put down the mug. “I found the key,” I said.";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(
        document.dialogue.lines[0].speaker.as_deref(),
        Some("narrator")
    );
    assert!(document.propositions.iter().any(|p| {
        &text[p.predicate[0]..p.predicate[1]] == "found"
            && p.arguments
                .iter()
                .any(|a| a.entity.as_deref() == Some("narrator"))
    }));
}

#[test]
fn conflicting_narrator_introductions_leave_an_unnamed_voice_unresolved() {
    let text = "My name is Lynn Voss. I put down the mug. I crossed the hall. “It’s ready,” I said.\n\nMy name is Nadia Hart. I reached the door. I saw the light. “It’s open,” I said.";
    let document = analyze_document(text, &Options::default()).unwrap();
    assert!(document
        .characters
        .iter()
        .all(|profile| profile.id != "narrator"));
}

#[test]
fn consecutive_untagged_actions_keep_the_explicit_narrative_subject() {
    let text = "Nora took a chair. She stepped back. She sat down.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    let start = text.rfind("She").unwrap();
    assert!(graph
        .mentions
        .iter()
        .any(|mention| { mention.id == "nora" && mention.span == [start, start + "She".len()] }));
    let start = text.find("sat").unwrap();
    assert!(graph.propositions.iter().any(|proposition| {
        proposition.predicate == [start, start + "sat".len()]
            && proposition
                .arguments
                .iter()
                .any(|argument| argument.entity.as_deref() == Some("nora"))
    }));
}

#[test]
fn a_new_paragraph_makes_a_subject_chain_less_likely() {
    let chance = |text: &str| {
        let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
        let start = text.rfind("She").unwrap();
        let mention = graph
            .mentions
            .into_iter()
            .find(|m| m.id == "nora" && m.span == [start, start + "She".len()]);
        mention.unwrap().confidence.unwrap()
    };
    let apart = chance("Nora took a chair. She stepped back.\n\nShe sat down.");
    assert!(apart < chance("Nora took a chair. She stepped back. She sat down."));
}

#[test]
fn a_single_line_break_can_preserve_a_grammatical_subject() {
    let text = "Nora took a chair.\nShe stepped back.\nShe sat down.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    let start = text.rfind("She").unwrap();
    assert!(graph
        .mentions
        .iter()
        .any(|mention| { mention.id == "nora" && mention.span == [start, start + "She".len()] }));
}

#[test]
fn changing_subject_pronouns_ends_the_unconfirmed_chain() {
    let text = "Nora took a chair. She stepped back. He sat down.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    let start = text.rfind("He").unwrap();
    assert!(!graph
        .mentions
        .iter()
        .any(|mention| { mention.id == "nora" && mention.span == [start, start + "He".len()] }));
}

#[test]
fn a_named_addressee_grounds_second_person_event_arguments() {
    let text = "Nora entered. “Nora, you locked the gate,” said Dev.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    assert_eq!(graph.dialogue.lines[0].listener.as_deref(), Some("nora"));
    assert!(graph.characters.iter().any(|c| c.id == "nora"));
    let start = text.find("you").unwrap();
    assert!(graph
        .mentions
        .iter()
        .any(|mention| { mention.id == "nora" && mention.span == [start, start + "you".len()] }));
    assert!(graph.propositions.iter().any(|p| {
        &text[p.predicate[0]..p.predicate[1]] == "locked"
            && p.arguments.iter().any(|a| {
                a.span == [start, start + "you".len()] && a.entity.as_deref() == Some("nora")
            })
    }));
}

#[test]
fn an_outer_addressee_does_not_link_the_second_person_in_a_nested_account() {
    for text in [
        "Nora entered. “You heard my brother say ‘You can stay,’” said Dev to Nora.",
        "Nora entered. “You heard my brother say 'You can stay,'” said Dev to Nora.",
    ] {
        let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
        let outer = text.find("You").unwrap();
        let inner = text.rfind("You").unwrap();
        assert!(graph.mentions.iter().any(|mention| {
            mention.id == "nora" && mention.span == [outer, outer + "You".len()]
        }));
        assert!(!graph
            .mentions
            .iter()
            .any(|mention| { mention.span == [inner, inner + "You".len()] }));
    }
}

#[test]
fn a_group_addressee_does_not_bind_second_person_to_one_member() {
    let text = "“You can stay,” said Dev to Nora and Len.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    assert!(graph.dialogue.lines[0].listener.is_none());
    let start = text.find("You").unwrap();
    assert!(!graph
        .mentions
        .iter()
        .any(|mention| { mention.span == [start, start + "You".len()] }));
}

#[test]
fn a_coordinated_action_does_not_clear_a_single_address() {
    let text = "“Take this,” Nora said to Dev and left.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    assert_eq!(graph.dialogue.lines[0].listener.as_deref(), Some("dev"));
}

#[test]
fn a_report_with_a_recipient_keeps_its_nested_first_person_separate() {
    let text = "“She told me, 'I forgive you,' and I stayed,” Nora said.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    let inner = text.find('I').unwrap();
    let outer = text.rfind('I').unwrap();
    assert!(graph
        .mentions
        .iter()
        .any(|m| m.id == "nora" && m.span == [outer, outer + 1]));
    assert!(!graph.mentions.iter().any(|m| m.span == [inner, inner + 1]));
}

#[test]
fn a_reporting_role_can_resume_by_definite_reference() {
    for text in [
        "“Come inside,” a nurse said. The door closed. “You can sit here,” the nurse replied.",
        "“Come inside,” a nurse said.\n\n“Wait here,” the nurse replied.",
    ] {
        let doc = analyze_document(text, &Options::default()).unwrap();
        assert_eq!(doc.dialogue.lines.len(), 2);
        for line in &doc.dialogue.lines {
            assert_eq!(line.speaker.as_deref(), Some("the nurse"));
        }
        let profile = doc.characters.iter().find(|p| p.id == "the nurse").unwrap();
        for alias in ["a nurse", "the nurse"] {
            assert!(profile.aliases.iter().any(|a| a == alias));
        }
    }

    // A second indefinite may be somebody else: the first nurse stays, without it as evidence.
    let again =
        "“Come inside,” a nurse said. The door closed. “You can sit here,” a nurse replied.";
    let doc = analyze_document(again, &Options::default()).unwrap();
    let lines = &doc.dialogue.lines;
    assert_eq!(lines[0].speaker.as_deref(), Some("the nurse"));
    assert!(lines[1].confidence < lines[0].confidence);
    let second = again.rfind("a nurse").unwrap();
    assert!(!doc.mentions.iter().any(|m| m.span[0] == second));
}

#[test]
fn surname_titles_remain_distinct_from_a_given_name_they_meet() {
    let text = "Mr. Finn Holt received a parcel. Mr. Holt greeted Finn. “Go,” said Mr. Holt. “Gladly,” said Finn.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let find = |id| doc.characters.iter().find(|p| p.id == id).unwrap();
    assert_eq!(find("mr_holt").aliases, ["Mr. Holt"]);
    assert_eq!(find("finn_holt").aliases, ["Finn", "Mr. Finn Holt"]);
    assert_eq!(doc.dialogue.lines[0].speaker.as_deref(), Some("mr_holt"));
    assert_eq!(doc.dialogue.lines[1].speaker.as_deref(), Some("finn_holt"));
}

#[test]
fn a_reply_can_retrieve_a_distinctive_address_without_resolving_it_as_the_listener() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    for (opening, address, expected) in [
        (
            "Célia Moreno signed the ledger.",
            "Wait here, Célia.",
            Some(("célia_moreno", "Célia")),
        ),
        (
            "Mother stood by the window. Mother closed the gate.",
            "Wait here, mother.",
            Some(("mother", "mother")),
        ),
        ("Célia Moreno met Célia Adler.", "Wait here, Célia.", None),
        (
            "Mother stood by the window. Mother closed the gate.",
            "She is a mother.",
            None,
        ),
        (
            "Célia Moreno signed the ledger.",
            "Then he said, ‘Wait here, Célia.’",
            None,
        ),
    ] {
        let text = format!(
            "{opening} {}\n\n“{address}”\n\n“Until when?”",
            "The road ran over the far hill. ".repeat(190)
        );
        let (_, trace) = analyze_document_with_hypotheses(
            &text,
            &Options::default(),
            Resolution::Tracker,
            QuoteMerging::Reconstructed,
        )
        .unwrap();
        let reply_start = text.rfind('“').unwrap();
        let reply = trace
            .quotes
            .iter()
            .find(|r| r.span[0] == reply_start)
            .unwrap();
        let options: Vec<_> = reply
            .candidates
            .iter()
            .zip(&reply.source_mentions)
            .filter_map(|((id, _), source)| {
                let [a, b] = (*source)?;
                let id = id.as_deref()?;
                matches!(id, "célia_moreno" | "célia_adler" | "mother").then_some((id, &text[a..b]))
            })
            .collect();
        assert_eq!(
            options,
            expected.into_iter().collect::<Vec<_>>(),
            "{address}"
        );
    }
}

#[test]
fn an_address_drops_out_after_its_last_supported_dialogue_turn() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    for (repeated, last) in [(false, 2), (true, 10)] {
        let address = if repeated {
            "“Wait here, Célia.”\n\n“Stay there, Célia.”"
        } else {
            "“Wait here, Célia.”"
        };
        let text = format!(
            "Célia Moreno signed the ledger. {}\n\n{address}{}",
            "The road ran over the far hill. ".repeat(190),
            "\n\n“Until when?”".repeat(12)
        );
        let (_, trace) = analyze_document_with_hypotheses(
            &text,
            &Options::default(),
            Resolution::Tracker,
            QuoteMerging::Reconstructed,
        )
        .unwrap();
        for i in [last - 1, last, last + 1] {
            assert_eq!(
                trace.quotes[i]
                    .candidates
                    .iter()
                    .any(|(id, _)| id.as_deref() == Some("célia_moreno")),
                i <= last
            );
        }
    }
}

#[test]
fn a_named_address_proposes_a_grounded_participant_for_four_nearby_turns() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    let text = format!(
        "“Élodie, you heard me,” said Nora.\n\n“{}”{}",
        "We waited here. ".repeat(90),
        "\n\n“What happened?”".repeat(5)
    );
    let (doc, trace) = analyze_document_with_hypotheses(
        &text,
        &Options::default(),
        Resolution::Tracker,
        QuoteMerging::Reconstructed,
    )
    .unwrap();
    assert!(doc.characters.iter().any(|p| p.aliases == ["Élodie"]));
    assert_eq!(doc.dialogue.lines[0].listener.as_deref(), Some("élodie"));
    for i in [3, 4, 5] {
        let row = &trace.quotes[i];
        let source = row
            .candidates
            .iter()
            .zip(&row.source_mentions)
            .find(|((id, _), _)| id.as_deref() == Some("élodie"))
            .and_then(|(_, span)| *span)
            .map(|[a, b]| &text[a..b]);
        assert_eq!(source, (i <= 4).then_some("Élodie"));
    }
}

#[test]
fn a_reporting_subject_survives_an_adverb_and_a_pronominal_tag_keeps_its_local_actor() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    for (text, expected) in [
        ("Uma quietly said, “It is late.”", Some("Uma")),
        ("Tamsin stood up. “I know,” she said.", Some("Tamsin")),
        ("Rain fell. “I know,” she said.", None),
        ("‘Red River’ was her novel. The label read ‘fragile’.\n\n‘I can't carry James’ bags,’ she said.", None)
    ] {
        let (_, trace) = analyze_document_with_hypotheses(text, &Options::default(),
            Resolution::Tracker, QuoteMerging::Reconstructed).unwrap();
        let [line] = trace.quotes.as_slice() else { panic!("expected one spoken quotation") };
        let sources: Vec<_> = line.candidates.iter().zip(&line.source_mentions)
            .filter(|((id,_),_)| id.is_some())
            .map(|(_,span)| { let [a,b] = span.unwrap(); &text[a..b] })
            .collect();
        assert_eq!(sources, expected.into_iter().collect::<Vec<_>>());
    }
}

#[test]
fn recurring_reporting_subjects_keep_their_distinguishing_words() {
    let text = "“Come inside,” said the Woman in Grey Silk.\n\n“Stay here,” said the Man in Grey Silk.\n\n“I insist,” said the Woman in Grey Silk.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let ids: Vec<_> = doc
        .dialogue
        .lines
        .iter()
        .map(|l| l.speaker.as_deref())
        .collect();
    assert_eq!(ids[0], Some("woman_in_grey_silk"));
    assert_eq!(ids[2], ids[0]);
    assert_ne!(ids[1], ids[0]);
    let p = doc
        .characters
        .iter()
        .find(|c| c.id == "woman_in_grey_silk")
        .unwrap();
    assert!(p.aliases.iter().any(|a| a == "Woman in Grey Silk"));
    let qualified = "The woman in black said, “Stop.”\n\n“Why?” said the woman in black.\n\nWe saw the woman in black lace.";
    let doc = analyze_document(qualified, &Options::default()).unwrap();
    let longer = qualified.rfind("the woman").unwrap();
    assert!(doc.characters.iter().any(|p| p.id == "woman_in_black"));
    assert!(!doc
        .mentions
        .iter()
        .any(|m| m.id == "woman_in_black" && m.span[0] == longer));
    let ordinary = "“Stop,” said the man in surprise. “Why?” said the man in surprise.";
    let doc = analyze_document(ordinary, &Options::default()).unwrap();
    assert!(!doc.characters.iter().any(|c| c.id.contains("surprise")));
}

#[test]
fn a_reporting_clause_can_ground_a_surname_that_also_names_a_place() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    let text = "Mr. Paris met Ada. They traveled to Paris. “Wait here,” said Paris.";
    let (doc, trace) = analyze_document_with_hypotheses(
        text,
        &Options::default(),
        Resolution::Tracker,
        QuoteMerging::Reconstructed,
    )
    .unwrap();
    assert_eq!(doc.dialogue.lines[0].speaker.as_deref(), Some("mr_paris"));
    let report = text.rfind("Paris").unwrap();
    let at = trace.quotes[0]
        .candidates
        .iter()
        .position(|(id, _)| id.as_deref() == Some("mr_paris"))
        .unwrap();
    assert_eq!(
        trace.quotes[0].source_mentions[at],
        Some([report, report + 5])
    );
    let city = text.find("to Paris").unwrap() + 3;
    assert!(!doc
        .mentions
        .iter()
        .any(|m| m.id == "mr_paris" && m.span == [city, city + 5]));
}

#[test]
fn a_possessive_reporting_subject_links_the_whole_kin_phrase() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    for (owner, id, phrase, report) in [
        ("Ada", "ada", "Ada’s sister", "Ada’s sister said"),
        ("Ada", "ada", "Ada's sister", "Ada's sister said"),
        (
            "Ada Pike",
            "ada_pike",
            "Ada Pike’s sister",
            "Ada Pike’s sister said",
        ),
        ("Ada", "ada", "Ada’s sister", "said Ada’s sister"),
    ] {
        let text =
            format!("{owner} stood by the door. “Wait,” {report}. “Very well,” {owner} said.");
        let (doc, trace) = analyze_document_with_hypotheses(
            &text,
            &Options::default(),
            Resolution::Tracker,
            QuoteMerging::Reconstructed,
        )
        .unwrap();
        let relative = doc
            .characters
            .iter()
            .find(|p| p.id == format!("{id}'s sister"))
            .unwrap();
        assert_eq!(relative.aliases, [phrase]);
        assert_eq!(relative.family.len(), 1);
        assert_eq!(relative.family[0].relative, id);
        assert_eq!(relative.family[0].role, "sister");
        let row = &trace.quotes[0];
        let source = row
            .candidates
            .iter()
            .zip(&row.source_mentions)
            .find_map(|((id, _), span)| (id.as_deref() == Some(&relative.id)).then_some(*span))
            .flatten()
            .unwrap();
        assert_eq!(&text[source[0]..source[1]], phrase);
        assert_eq!(
            doc.dialogue.lines[0].speaker.as_deref(),
            Some(relative.id.as_str())
        );
        assert_eq!(doc.dialogue.lines[1].speaker.as_deref(), Some(id));
    }
}

#[test]
fn an_unnamed_relative_requires_narrative_evidence_from_the_possessor() {
    let narration = "I crossed the kitchen. I put down the mug. “Come home,” I said.";
    let doc = analyze_document(
        &format!("{narration}\n\n“Not yet,” my wife said."),
        &Options::default(),
    )
    .unwrap();
    let wife = doc.characters.iter().find(|p| p.id == "my wife").unwrap();
    assert_eq!(wife.family[0].relative, "narrator");
    for speech in [
        "“My wife nodded.”",
        "‘My wife nodded.’",
        "'My wife nodded.'",
    ] {
        let doc = analyze_document(
            &format!("{narration}\n\nNora said, {speech}"),
            &Options::default(),
        )
        .unwrap();
        assert!(!doc.characters.iter().any(|p| p.id == "my wife"));
    }
}

#[test]
fn reporting_roles_require_an_identifiable_human_source() {
    let text = "“Mine,” said the duty inspector. “Yes,” the duty inspector quietly replied.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(doc.dialogue.lines.len(), 2);
    assert!(doc
        .dialogue
        .lines
        .iter()
        .all(|q| q.speaker.as_deref() == Some("the duty inspector")));
    let text = "“One,” said cook. “Two,” replied cook.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(doc.dialogue.lines.len(), 2);
    assert!(doc
        .dialogue
        .lines
        .iter()
        .all(|q| q.speaker.as_deref() == Some("cook")));
    for (text, unsupported) in [
        ("“Once,” said cook.", "cook"),
        ("“Stop,” said a solemn voice.", "the solemn voice"),
        (
            "They wrote a song about it called “Day and Night”.",
            "the song about it",
        ),
    ] {
        let doc = analyze_document(text, &Options::default()).unwrap();
        assert!(!doc.characters.iter().any(|p| p.id == unsupported));
    }
}

#[test]
fn weak_distant_roles_require_repeated_local_evidence() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    for (reports, distance, keep) in [(2, 60, false), (3, 60, false), (4, 60, true), (1, 1, true)] {
        let text = format!(
            "{}{}\n\n“Anyone here?”",
            "“Halt,” said the duty inspector.\n\n".repeat(reports),
            "The cupboard stood open. ".repeat(distance)
        );
        let (_, trace) = analyze_document_with_hypotheses(
            &text,
            &Options::default(),
            Resolution::Tracker,
            QuoteMerging::Reconstructed,
        )
        .unwrap();
        assert_eq!(trace.quotes.len(), reports + 1);
        assert_eq!(
            trace
                .quotes
                .last()
                .unwrap()
                .candidates
                .iter()
                .any(|(id, _)| id.as_deref() == Some("the duty inspector")),
            keep
        );
    }
}
#[test]
fn a_particle_in_a_reporting_verb_is_not_a_bare_speaker() {
    let text = "Someone called out, “Come in.” Someone cried out, “Wait.”";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert!(!doc.characters.iter().any(|p| p.id == "out"));
    assert_eq!(doc.dialogue.lines.len(), 2);
    assert!(doc.dialogue.lines.iter().all(|line| line.speaker.is_none()));
}

#[test]
fn recurring_descriptions_can_ground_a_longer_reporting_subject() {
    let text = "The young sailor nodded.\n\n“Steady,” said the weary young sailor.\n\nThe young sailor set down the rope.\n\n“Hold,” the old sailor said.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(
        doc.dialogue.lines[0].speaker.as_deref(),
        Some("the young sailor")
    );
    assert_ne!(doc.dialogue.lines[1].speaker, doc.dialogue.lines[0].speaker);
    let sailor = doc
        .characters
        .iter()
        .find(|p| p.id == "the young sailor")
        .unwrap();
    assert!(sailor.aliases.iter().any(|s| s == "weary young sailor"));
    let other = text.replace("The young sailor set down", "Another young sailor set down");
    let doc = analyze_document(&other, &Options::default()).unwrap();
    assert_ne!(
        doc.dialogue.lines[0].speaker.as_deref(),
        Some("the young sailor")
    );
}

#[test]
fn narrative_first_person_supplies_a_source_even_without_an_i_said_tag() {
    use narrative_graph::heuristic::{analyze_document_with_hypotheses, QuoteMerging, Resolution};
    let text = "Beside me lay a brass key. At noon I found the lock. On my way out I heard the latch.\n\n“Who is there?”";
    let (doc, trace) = analyze_document_with_hypotheses(
        text,
        &Options::default(),
        Resolution::Tracker,
        QuoteMerging::Reconstructed,
    )
    .unwrap();
    assert!(doc.characters.iter().any(|p| p.id == "narrator"));
    let row = &trace.quotes[0];
    let source = row
        .candidates
        .iter()
        .zip(&row.source_mentions)
        .find(|((id, _), _)| id.as_deref() == Some("narrator"))
        .unwrap()
        .1
        .unwrap();
    assert!(matches!(&text[source[0]..source[1]], "I" | "me" | "my"));
    assert!(doc
        .mentions
        .iter()
        .any(|m| m.id == "narrator" && m.span == source));
}

#[test]
fn a_quoted_or_framed_first_person_account_stays_within_its_frame() {
    for text in [
        "Nora opened a letter. ‘I crossed the river. I checked my watch. Behind me I heard a splash.’ Then she folded the paper.",
        "Nora opened a letter. \"I crossed the river. I checked my watch. Behind me I heard a splash.\" Then she folded the paper.",
        "Mara read the note:\n\nI crossed the river. I checked my watch. Behind me I heard a splash.\n\nMara folded the paper.",
    ] {
        let doc = analyze_document(text,&Options::default()).unwrap();
        assert!(!doc.characters.iter().any(|p| p.id=="narrator"));
    }
    let narration =
        "Beside me lay a brass key. At noon I found the lock. To my left I heard a latch.";
    for words in [
        "‘I lost my ring,’",
        "'I lost my ring,'",
        "“I lost my ring,”",
        "‘Listen here. My name is Wren. I lost my ring,’",
    ] {
        let text = format!("{narration}\n\n{words} said Nora.");
        let doc = analyze_document(&text, &Options::default()).unwrap();
        assert!(doc.characters.iter().any(|p| p.id == "narrator"));
        assert!(!doc
            .mentions
            .iter()
            .any(|m| m.span[0] > narration.len() && m.id == "narrator"));
    }
}

#[test]
fn crlf_text_resolves_like_its_lf_original() {
    let lf = "Hold on.\n\nTom said, \"Come here.\"\n\"Why?\" asked Nora.\n\"Because,\" said Tom.\n\"Fine,\" she said.";
    let crlf = lf.replace('\n', "\r\n");
    // Byte offsets differ between the two encodings, so compare everything but numbers.
    let shape = |text: &str| -> String {
        let graph = analyze_document(text, &Options::default()).unwrap();
        format!("{:?}{:?}", graph.mentions, graph.dialogue)
            .chars()
            .filter(|c| !c.is_ascii_digit())
            .collect()
    };
    assert_eq!(shape(lf), shape(&crlf));
}

#[test]
fn the_speaker_model_reader_keeps_its_training_speech_verbs() {
    let tag = |document: narrative_graph::DocumentAnalysis, text: &str, verb: &str| {
        let line = document.dialogue.lines.last();
        line.and_then(|line| line.tag_span)
            .is_some_and(|[a, b]| text[a..b].contains(verb))
    };
    // The last verb the model was trained with, then the first and the last added since.
    for (verb, in_training) in [("suggested", true), ("pursued", false), ("mutters", false)] {
        let text = format!("Nora and Dev reached the gate.\n\n“We go at dawn,” Nora {verb}.");
        let current = analyze_document(&text, &Options::default()).unwrap();
        let trained =
            narrative_graph::heuristic::analyze_document_as_trained(&text, &Options::default())
                .unwrap();
        assert!(tag(current, &text, verb), "{verb}");
        assert_eq!(tag(trained, &text, verb), in_training, "{verb}");
    }
}

/// Who says each line, and its words.
fn said(text: &str) -> Vec<(Option<String>, Vec<&str>)> {
    let document = analyze_document(text, &Options::default()).unwrap();
    let words = |spans: &[[usize; 2]]| spans.iter().map(|&[a, b]| text[a..b].trim()).collect();
    document
        .dialogue
        .lines
        .iter()
        .map(|line| (line.speaker.clone(), words(&line.spoken_spans)))
        .collect()
}

#[test]
fn english_that_opens_speech_with_a_dash_alone_is_read_as_dialogue() {
    let page = "Buck Mulligan looked down.\n\n\
        —Come up, Kinch! Mulligan called.\n\n\
        Stephen Dedalus stepped up.\n\n\
        —Is it long? Stephen asked quietly. Nobody said that.\n\n\
        —It is not, Haines said. Wait here.\n\n\
        They went down.";
    for text in [page.to_string(), page.replace('—', "--")] {
        let lines = said(&text);
        let speakers: Vec<_> = lines.iter().map(|(who, _)| who.as_deref()).collect();
        assert_eq!(
            speakers,
            [
                Some("buck_mulligan"),
                Some("stephen_dedalus"),
                Some("haines")
            ],
            "{lines:?}"
        );
        let words: Vec<_> = lines
            .iter()
            .map(|(_, parts)| {
                parts
                    .iter()
                    .map(|p| p.trim_start_matches(['—', '-']))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!(
            words,
            [
                vec!["Come up, Kinch!"],
                vec!["Is it long?", "Nobody said that."],
                vec!["It is not,", "Wait here."]
            ]
        );
    }
    // Every turn but one stands inside a line, after the words that lead into it.
    let inside = "He hid under the table.\nHis mother said: —O, Stephen will apologize.\n\
        Dante said: —O, if not, the eagles will come.\n—Pull out his eyes.\nThey went down.";
    for text in [inside.to_string(), inside.replace('—', "-- ")] {
        assert_eq!(said(&text).len(), 3, "{:?}", said(&text));
    }
    // A colon and a dash before a list are not speech.
    let list = "He packed: —Bread and cheese.\nShe packed: —Apples.\nWe packed: —Nothing.";
    assert_eq!(said(list), []);
    let sources = "To thine own self be true.\n\n—William Shakespeare\n\nTo be great is to be misunderstood.\n\n\
        —Ralph Waldo Emerson\n\nHope is the thing with feathers.\n\n—Emily Dickinson\n\nCall me Ishmael.\n\n—Herman Melville";
    assert_eq!(said(sources), []);
}

#[test]
fn an_untagged_quotation_is_speech_when_what_leads_into_it_announces_it() {
    for (text, spoken) in [
        ("CHAPTER I. “TOM!” No answer came from the yard.", true),
        (
            "Aunt Polly went to the door; “I never did see the like of that boy.”",
            true,
        ),
        (
            "Then came the slow reply, “not a soul about the place knew of it.”",
            true,
        ),
        (
            "On the stone were these lines, “Here lies a good man.”",
            false,
        ),
        ("He bought a book entitled “The Way of the World.”", false),
    ] {
        assert_eq!(!said(text).is_empty(), spoken, "{text}");
    }
}

fn cast_and_speakers(text: &str) -> (Vec<String>, Vec<Option<String>>) {
    let doc = analyze_document(text, &Options::default()).unwrap();
    (
        doc.characters.into_iter().map(|c| c.id).collect(),
        doc.dialogue.lines.into_iter().map(|l| l.speaker).collect(),
    )
}

#[test]
fn a_man_named_beside_his_wife_is_not_joined_to_her() {
    let (cast, speakers) = cast_and_speakers(concat!(
        "Mrs. Merivale poured the tea. Merivale lit a cigar by the window.\n\n",
        "“Will you sit down?” said Mrs. Merivale.\n\n",
        "“I shall stand,” said Merivale.\n\n",
        "“As you like,” said Mrs. Merivale.\n\n",
        "Merivale laughed at his wife.",
    ));
    assert_eq!(cast, ["merivale", "mrs_merivale"]);
    assert_eq!(
        speakers.iter().map(Option::as_deref).collect::<Vec<_>>(),
        [Some("mrs_merivale"), Some("merivale"), Some("mrs_merivale")]
    );
}

#[test]
fn an_exclamation_and_a_question_name_nobody() {
    let (cast, _) = cast_and_speakers(concat!(
        "“O, not at all,” said Clara. “O, I am sure of it.”\n\n",
        "“O, very well,” Edward said. “Will you come in? May I take your coat?”\n\n",
        "“O, thank you,” said Clara.",
    ));
    assert_eq!(cast, ["clara", "edward"]);
}

#[test]
fn whoever_tells_the_story_is_not_somebody_it_names() {
    for text in [
        concat!(
            "I met George Darrow at the station. Darrow was late, and George Darrow never hurried.\n\n",
            "“George Darrow!” I cried.\n\n“I am here,” said he.\n\n",
            "I took George Darrow by the arm and we walked on.",
        ),
        concat!(
            "I ran down the hill.\n\n“Toni! Toni! Toni!” my mother shouted.\n\n",
            "“I am coming,” I said.\n\n",
            "I ran faster, and Toni ran beside me, and my mother waited for us at the gate.",
        ),
    ] {
        let doc = analyze_document(text, &Options::default()).unwrap();
        let named = |id: &str| id.contains("darrow") || id == "toni";
        assert!(
            doc.mentions
                .iter()
                .filter(|m| &text[m.span[0]..m.span[1]] == "I" && m.span[0] < 60)
                .all(|m| !named(&m.id)),
            "{:?}",
            doc.mentions
        );
    }
}

#[test]
fn a_storyteller_who_gives_their_name_goes_by_it() {
    let scene = |tag: &str| {
        format!(
            "I bowed to the lady at the desk.\n\n“My name is Cameron,” {tag}.\n\n\
             “We expected you,” she answered.\n\nI put down my bag. I was tired."
        )
    };
    let (_, own) = cast_and_speakers(&scene("I said"));
    assert_eq!(own[0].as_deref(), Some("cameron"));
    let told = scene("he said");
    let doc = analyze_document(&told, &Options::default()).unwrap();
    assert!(doc
        .mentions
        .iter()
        .all(|m| &told[m.span[0]..m.span[1]] != "I" || m.id != "cameron"));
}

#[test]
fn people_who_share_part_of_a_name_stay_apart() {
    for (text, expected) in [
        (
            concat!(
                "\"Well?\" inquired Molly, who was tranquilly rocking back and forth. ",
                "\"Oh, Polly, I almost forgot to tell you,\" said Alan.\n\n",
                "\"What is it?\" asked Polly.\n\n\"You must guess,\" said Alan.\n\n",
                "\"I never guess,\" said Polly, and she laughed. Molly looked up at her.",
            ),
            &["molly", "alan", "polly", "alan", "polly"][..],
        ),
        (
            concat!(
                "Lady Atherley poured the tea. \"Pray, how do you do?\" said Lady Atherley.\n\n",
                "\"Well enough,\" said Atherley. He put down his cup.\n\n",
                "\"There is nothing to eat,\" said Lady Atherley.\n\n",
                "\"Then we shall starve,\" said Atherley, and he laughed.",
            ),
            &["lady_atherley", "atherley", "lady_atherley", "atherley"],
        ),
        (
            concat!(
                "\"Mrs. Carter is here,\" said the nurse.\n\n\"Well,\" said Carter. He shook his head.\n\n",
                "Mrs. Carter came in. \"I waited,\" said Mrs. Carter, and she sat down.\n\n",
                "\"I know,\" said Carter.",
            ),
            &["the nurse", "carter", "mrs_carter", "carter"],
        ),
        (
            concat!(
                "Miss Kano Ume-ko sat by the door. \"I am tired,\" said Ume-ko.\n\n",
                "\"Wait,\" said Kano in a troubled voice. He rose from the mat.\n\n",
                "\"Father,\" said Miss Kano Ume-ko, \"let us go.\" Ume-ko took his hand.\n\n",
                "\"Maybe,\" said Kano. He looked at the boy.",
            ),
            &["kano_ume-ko", "kano", "kano_ume-ko", "kano"],
        ),
    ] {
        let (_, speakers) = cast_and_speakers(text);
        let speakers = speakers.iter().map(|s| s.as_deref().unwrap_or("nobody"));
        assert_eq!(speakers.collect::<Vec<_>>(), expected);
    }
}

#[test]
fn a_castle_is_no_character() {
    let (cast, speakers) = cast_and_speakers(concat!(
        "I asked my host whether I might walk to Castle Fyles before dinner.\n\n",
        "“It is a long way,” said Mr. Dunne. “Castle Fyles lies beyond the bog.”\n\n",
        "“I shall see Castle Fyles all the same,” I said.",
    ));
    assert!(!cast.iter().any(|id| id.contains("fyles")), "{cast:?}");
    assert_eq!(speakers[0].as_deref(), Some("mr_dunne"));
}

#[test]
fn a_storyteller_named_by_a_frame_goes_by_that_name() {
    let (_, speakers) = cast_and_speakers(concat!(
        "I am an old sailor, said Brisbane, and as I have no love for the land I kept to my ship.\n\n",
        "The mate came to me that night.\n\n“Who is aft?” I asked.\n\n",
        "“Nobody, sir,” said the mate.\n\n“Then who struck the bell?” I asked.",
    ));
    assert_eq!(
        speakers.first().and_then(|s| s.as_deref()),
        Some("brisbane")
    );
}
