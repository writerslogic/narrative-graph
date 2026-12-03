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
    assert!(document
        .mentions
        .iter()
        .all(|m| &ambiguous[m.span[0]..m.span[1]] != "She"));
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
fn a_new_paragraph_does_not_extend_an_unconfirmed_subject_chain() {
    let text = "Nora took a chair. She stepped back.\n\nShe sat down.";
    let graph = narrative_graph::analyze_document(text, &Default::default()).unwrap();
    let start = text.rfind("She").unwrap();
    assert!(!graph
        .mentions
        .iter()
        .any(|mention| { mention.id == "nora" && mention.span == [start, start + "She".len()] }));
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
