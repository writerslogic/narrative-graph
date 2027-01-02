use narrative_graph::{
    analyze_document, analyze_names_and_dialogue, CastMember, DocumentAnalysis, Language,
    LockState, NarrativeGraphError, Options,
};

fn member(id: &str, aliases: &[&str]) -> CastMember {
    CastMember {
        id: id.into(),
        aliases: aliases.iter().map(|a| a.to_string()).collect(),
    }
}

fn speakers<'a>(
    doc: &'a DocumentAnalysis,
    text: &'a str,
) -> Vec<(Option<&'a str>, Option<&'a str>)> {
    doc.dialogue
        .lines
        .iter()
        .map(|line| {
            (
                line.speaker.as_deref(),
                line.tag_span.map(|[start, end]| &text[start..end]),
            )
        })
        .collect()
}

fn ids(doc: &DocumentAnalysis) -> Vec<&str> {
    doc.characters.iter().map(|p| p.id.as_str()).collect()
}

fn read(text: &str) -> DocumentAnalysis {
    with_cast(text, Vec::new())
}

fn with_cast(text: &str, cast: Vec<CastMember>) -> DocumentAnalysis {
    let options = Options {
        cast,
        ..Options::default()
    };
    let doc = analyze_document(text, &options).unwrap();
    doc.validate_ranges(text).unwrap();
    doc
}

fn who(doc: &DocumentAnalysis) -> Vec<Option<&str>> {
    doc.dialogue
        .lines
        .iter()
        .map(|l| l.speaker.as_deref())
        .collect()
}

fn handovers(doc: &DocumentAnalysis) -> Vec<(&str, &str, &str)> {
    doc.transfers
        .iter()
        .map(|t| (t.giver.as_str(), t.receiver.as_str(), t.object.as_str()))
        .collect()
}

#[test]
fn interrupted_answers_keep_tags_out_of_spoken_evidence() {
    let text = "“Where do you work?” Ada asked.\n\n“At the Archive,” Ben said, “for nine years.”";
    let mut doc = read(text);
    let mut focused = analyze_names_and_dialogue(text, &Options::default()).unwrap();
    focused.validate_ranges(text).unwrap();

    let tag = doc.dialogue.lines[1].tag_span.unwrap();
    doc.dialogue.responses[0].cue = tag;
    assert!(doc.validate_ranges(text).is_err());

    let reply = &mut focused.dialogue.lines[1];
    assert_eq!(reply.spoken_spans.len(), 2);
    reply.spoken_spans[0][1] = tag[1];
    assert!(focused.validate_ranges(text).is_err());
}

#[test]
fn only_the_full_read_can_anchor_responses_and_story_cues() {
    let text = "“Where do you work?”\n\n“At the Archive.”";
    let mut doc = read(text);
    let mut focused = analyze_names_and_dialogue(text, &Options::default()).unwrap();
    focused.validate_ranges(text).unwrap();
    focused.dialogue.responses = doc.dialogue.responses.clone();
    assert!(focused.validate_ranges(text).is_err());

    let split_quote = [1, '“'.len_utf8()];
    doc.story.turns[0].act_cue = Some(split_quote);
    assert_eq!(
        doc.validate_ranges(text),
        Err(NarrativeGraphError::InvalidEvidenceSpan(split_quote))
    );
}

#[test]
fn attribution_confidence_accepts_only_finite_probabilities() {
    let text = "“Why?” Marco asked.";
    let mut doc = read(text);
    for confidence in [0.0, 1.0] {
        doc.dialogue.lines[0].confidence = Some(confidence);
        doc.validate_ranges(text).unwrap();
    }
    for confidence in [-f32::EPSILON, 1.0 + f32::EPSILON, f32::NAN] {
        doc.dialogue.lines[0].confidence = Some(confidence);
        assert!(matches!(
            doc.validate_ranges(text),
            Err(NarrativeGraphError::InvalidEvidenceConfidence(_))
        ));
    }
}

#[test]
fn link_endpoints_must_name_predicates_even_at_valid_utf8_offsets() {
    let text = "Éva closed the gate.\n\nTherefore, René left.";
    let mut doc = read(text);
    let subject = [0, "Éva".len()];
    doc.proposition_links[0].from = subject;
    assert_eq!(
        doc.validate_ranges(text),
        Err(NarrativeGraphError::InvalidEvidenceSpan(subject))
    );
}

#[test]
fn lock_and_event_triggers_must_belong_to_their_own_occurrences() {
    let text = "Elena locked the study door. Mr. Hale died.";
    let mut doc = read(text);
    let locked = doc.locks[0].trigger;
    let died = doc.events[0].trigger;
    doc.locks[0].trigger = died;
    assert!(doc.validate_ranges(text).is_err());
    doc.locks[0].trigger = locked;
    doc.events[0].trigger = locked;
    assert!(doc.validate_ranges(text).is_err());
}

#[test]
fn a_tag_span_covers_the_tag_that_names_the_speaker() {
    let text = "“Bring the lamp,” said Elena to Marco.\n\n“Why?” Marco asked.\n\n“It is dark.”";
    let doc = read(text);
    let lines = speakers(&doc, text);
    assert_eq!(
        lines[..2],
        [
            (Some("elena"), Some("said Elena to Marco")),
            (Some("marco"), Some("Marco asked"))
        ]
    );
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2].1, None, "{lines:?}");
}

#[test]
fn chinese_tags_cover_the_speaker_and_the_speech_verb() {
    let text = "林舟對沈夏說：「走吧！」沈夏道：「好。」";
    let opts = Options {
        aliases: [
            ("林舟".into(), "linzhou".into()),
            ("沈夏".into(), "shenxia".into()),
        ]
        .into(),
        language: Language::Chinese,
        ..Options::default()
    };
    let doc = analyze_document(text, &opts).unwrap();
    doc.validate_ranges(text).unwrap();
    assert_eq!(
        speakers(&doc, text),
        [
            (Some("linzhou"), Some("林舟對沈夏說")),
            (Some("shenxia"), Some("沈夏道"))
        ]
    );
}

#[test]
fn a_cast_attributes_dialogue_within_its_members() {
    let text = concat!(
        "“Is it late?” asked Mr. Voss.\n\n",
        "“Very,” said Ned.\n\n",
        "“Sit down,” said Mr. Okafor.\n\n",
        "“Coffee?” said Dev.",
    );
    let doc = with_cast(
        text,
        vec![
            member("ivo_voss", &["Ivo Voss", "Voss"]),
            member("edward", &["Edward"]),
            member("okafor", &["Mr. Okafor"]),
        ],
    );
    assert_eq!(
        speakers(&doc, text),
        [
            (Some("ivo_voss"), Some("asked Mr. Voss")),
            (Some("edward"), Some("said Ned")),
            (Some("okafor"), Some("said Mr. Okafor")),
            (None, None),
        ]
    );
    let characters = ids(&doc);
    for id in ["ivo_voss", "edward", "okafor", "dev"] {
        assert!(characters.contains(&id), "{characters:?}");
    }
    assert!(!characters.contains(&"ned"), "{characters:?}");

    assert_eq!(read(text).dialogue.lines[3].speaker.as_deref(), Some("dev"));
}

#[test]
fn a_cast_that_lists_the_narrator_keeps_the_narrators_lines() {
    let text = concat!(
        "I came down to the harbour at six. I had slept badly, and I was cold. ",
        "I found Mr. Okafor by the boats. I asked him for the key.\n\n",
        "“Have you been up long?” I said.\n\n",
        "“Since four,” said Mr. Okafor.\n\n",
        "I sat down on a crate. I did not know what to say, so I looked at the water. ",
        "I thought of my brother.\n\n",
        "“I will wait here,” I said.\n\n",
        "“Please yourself,” said Mr. Okafor.\n\n",
        "I waited an hour. I heard the bell, and I got up.",
    );
    let doc = with_cast(
        text,
        vec![
            member("narrator", &["narrator"]),
            member("okafor", &["Mr. Okafor"]),
        ],
    );
    assert_eq!(
        who(&doc),
        [
            Some("narrator"),
            Some("okafor"),
            Some("narrator"),
            Some("okafor")
        ]
    );
}

#[test]
fn people_who_are_only_described_speak() {
    let text = concat!(
        "Nora pushed the door open. ",
        "A druggist in a grey coat was counting pills behind the counter.\n\n",
        "“Is there anything for a cough?” asked Nora.\n\n",
        "The druggist put down his spoon. “There is syrup,” he said.\n\n",
        "“I will take it,” said Nora.\n\n",
        "The druggist wrapped the bottle. “Two shillings.”",
    );
    assert_eq!(
        who(&read(text)),
        [
            Some("nora"),
            Some("the druggist"),
            Some("nora"),
            Some("the druggist")
        ]
    );
}

#[test]
fn an_author_corrects_identities_with_names_the_output_shows() {
    let joined = "Ned lit the lamp. Edward watched.\n\n“Ready?” said Ned.\n\n“Yes,” said Edward.";
    let doc = read(joined);
    let person = doc
        .characters
        .iter()
        .find(|p| p.aliases.len() == 2)
        .expect("Ned and Edward read as one person");
    let pair = [person.aliases[0].clone(), person.aliases[1].clone()];
    let split = analyze_document(
        joined,
        &Options {
            separate: vec![pair],
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(who(&split), [Some("ned"), Some("edward")]);
    assert!(ids(&split).contains(&"ned") && ids(&split).contains(&"edward"));

    let apart =
        "Jo lit the lamp. Josephine watched.\n\n“Ready?” said Jo.\n\n“Yes,” said Josephine.";
    let doc = read(apart);
    assert!(ids(&doc).contains(&"jo") && ids(&doc).contains(&"josephine"));
    let merged = with_cast(apart, vec![member("josephine", &["Jo", "Josephine"])]);
    assert_eq!(who(&merged), [Some("josephine"), Some("josephine")]);
    assert!(!ids(&merged).contains(&"jo"));
}

#[test]
fn locks_transfers_and_attributes_are_read_from_narration() {
    let text = concat!(
        "Elena locked the study door. The drawer was not locked. ",
        "Marco gave Nora the brass key. Nora handed the letter back to Elena. ",
        "Dev took the lamp from Marco. Elena had grey eyes. ",
        "Marco's hair was short and dark. Nora was thirty years old.",
    );
    let doc = read(text);
    let locks: Vec<_> = doc
        .locks
        .iter()
        .map(|l| {
            (
                l.state,
                l.actor.as_deref(),
                l.object.as_str(),
                &text[l.object_span[0]..l.object_span[1]],
            )
        })
        .collect();
    assert_eq!(
        locks,
        [
            (
                LockState::Locked,
                Some("elena"),
                "study door",
                "the study door"
            ),
            (LockState::Unlocked, None, "drawer", "The drawer"),
        ]
    );
    let transfers: Vec<_> = doc
        .transfers
        .iter()
        .map(|t| {
            (
                t.giver.as_str(),
                t.receiver.as_str(),
                t.object.as_str(),
                &text[t.trigger[0]..t.trigger[1]],
            )
        })
        .collect();
    assert_eq!(
        transfers,
        [
            ("marco", "nora", "brass key", "gave"),
            ("nora", "elena", "letter", "handed"),
            ("marco", "dev", "lamp", "took"),
        ]
    );
    let attributes: Vec<_> = doc
        .attributes
        .iter()
        .map(|a| {
            (
                a.subject.as_str(),
                a.attribute.as_str(),
                a.value.as_str(),
                &text[a.value_span[0]..a.value_span[1]],
            )
        })
        .collect();
    assert_eq!(
        attributes,
        [
            ("elena", "eyes", "grey", "grey"),
            ("marco", "hair", "short and dark", "short and dark"),
            ("nora", "age", "thirty", "thirty"),
        ]
    );
}

#[test]
fn hypotheticals_questions_denials_speech_and_gestures_state_no_evidence() {
    let text = concat!(
        "If Elena locked the door, Marco would know. Did Marco give Nora the key? ",
        "Elena did not lock the gate. “I gave Dev the ring,” said Nora. ",
        "Elena gave Marco a look. Marco took comfort from Nora. ",
        "Her eyes were fixed on the door. Marco locked eyes with Dev.",
    );
    let doc = read(text);
    assert!(doc.locks.is_empty(), "{:?}", doc.locks);
    assert!(doc.transfers.is_empty(), "{:?}", doc.transfers);
    assert!(doc.attributes.is_empty(), "{:?}", doc.attributes);
}

#[test]
fn joined_names_rename_their_evidence() {
    let text = "Nora met Ned and Edward. Ned locked the gate. Edward gave Nora the key. Ned had grey eyes.";
    let doc = read(text);
    let actors: Vec<_> = doc
        .locks
        .iter()
        .filter_map(|l| l.actor.as_deref())
        .chain(doc.transfers.iter().map(|t| t.giver.as_str()))
        .chain(doc.attributes.iter().map(|a| a.subject.as_str()))
        .collect();
    assert_eq!(actors, ["ned", "ned", "ned"]);
}

#[test]
fn novel_phrasings_of_locks_and_transfers_are_read() {
    let text = concat!(
        "Marco took the lamp from the table and handed it to Nora. ",
        "Dev drew two keys from his pocket, and quickly passed them to Elena. ",
        "Elena knew she was hungry, so Nora handed her a plate of sandwiches. ",
        "Elena was given the brass key by Marco. ",
        "Nora brought Dev the letter. Dev got a parcel from Marco. ",
        "Elena closed the drawer and carefully locked it. ",
        "All the doors of the bedroom had been bolted on the inside. ",
        "The study door was also locked or bolted. The cellar had been kept locked.",
    );
    let doc = read(text);
    let transfers: Vec<_> = doc
        .transfers
        .iter()
        .map(|t| {
            (
                t.giver.as_str(),
                t.receiver.as_str(),
                t.object.as_str(),
                &text[t.object_span[0]..t.object_span[1]],
            )
        })
        .collect();
    assert_eq!(
        transfers,
        [
            ("marco", "nora", "lamp", "the lamp"),
            ("dev", "elena", "keys", "two keys"),
            (
                "nora",
                "elena",
                "plate of sandwiches",
                "a plate of sandwiches"
            ),
            ("marco", "elena", "brass key", "the brass key"),
            ("nora", "dev", "letter", "the letter"),
            ("marco", "dev", "parcel", "a parcel"),
        ]
    );
    let locks: Vec<_> = doc
        .locks
        .iter()
        .map(|l| (l.state, l.actor.as_deref(), l.object.as_str()))
        .collect();
    assert_eq!(
        locks,
        [
            (LockState::Locked, Some("elena"), "drawer"),
            (LockState::Locked, None, "doors"),
            (LockState::Locked, None, "study door"),
            (LockState::Locked, None, "cellar"),
        ]
    );
    let alone = "Dev knew he was late, and Elena gave him a torch.";
    let doc = read(alone);
    assert_eq!(doc.transfers.len(), 1);
    assert_eq!(
        [
            doc.transfers[0].giver.as_str(),
            doc.transfers[0].receiver.as_str()
        ],
        ["elena", "dev"]
    );
}

#[test]
fn hedges_and_unresolved_pronouns_state_nothing() {
    let text = concat!(
        "Marco hardly gave Nora the key. Elena probably locked the door. ",
        "The gate was apparently locked. Dev handed it to Nora. ",
        "Nora took the key from the lock, and passed it over. ",
        "Elena took the keys from Marco and locked it. ",
        "Marco gave Nora a nudge. Dev gave Elena an account of the trip.",
    );
    let doc = read(text);
    assert!(doc.locks.is_empty(), "{:?}", doc.locks);
    assert_eq!(handovers(&doc), [("marco", "elena", "keys")]);
}

fn analyze_with_stack(text: String, stack: usize) -> DocumentAnalysis {
    std::thread::Builder::new()
        .stack_size(stack)
        .spawn(move || analyze_document(&text, &Options::default()).unwrap())
        .unwrap()
        .join()
        .expect("analysis must not panic")
}

#[test]
fn of_chains_before_a_lock_phrase_reach_the_noun_without_exhausting_the_stack() {
    const SMALL_STACK: usize = 512 * 1024;
    let control = analyze_with_stack(
        "The door of the room of the house was locked.".into(),
        SMALL_STACK,
    );
    assert_eq!(control.locks.len(), 1, "{:?}", control.locks);
    assert_eq!(control.locks[0].object, "door");
    assert_eq!(control.locks[0].state, LockState::Locked);

    for hops in [10, 5_000] {
        let chain = format!("{}the door was locked", "the door of ".repeat(hops));
        let analysis = analyze_with_stack(chain, SMALL_STACK);
        assert_eq!(analysis.locks.len(), 1, "hops {hops}: {:?}", analysis.locks);
        assert_eq!(analysis.locks[0].object, "door", "hops {hops}");
    }
}

#[test]
fn a_then_or_and_before_the_verb_reads_each_event_once() {
    let doc = read("Elena then locked the study door.");
    assert_eq!(doc.locks.len(), 1, "{:?}", doc.locks);

    let doc = read("Elena unlocked the gate and then locked it.");
    let states: Vec<_> = doc.locks.iter().map(|l| l.state).collect();
    assert_eq!(
        states,
        [LockState::Unlocked, LockState::Locked],
        "{:?}",
        doc.locks
    );

    let doc = read("Marco gave Nora the key and then took the lamp from Dev.");
    assert_eq!(
        handovers(&doc),
        [("marco", "nora", "key"), ("dev", "marco", "lamp")],
        "{:?}",
        doc.transfers
    );
}

#[test]
fn transfers_are_emitted_in_document_order() {
    let text = "Dev smiled and took the lamp from Marco, and Nora gave Elena the key.";
    let doc = read(text);
    assert_eq!(doc.transfers.len(), 2, "{:?}", doc.transfers);
    assert!(doc.transfers.windows(2).all(|w| w[0].span <= w[1].span));
}

#[test]
fn singular_and_plural_ages_are_read() {
    for (text, value) in [
        ("Nora was one year old.", "one"),
        ("Dev was 1 year old.", "1"),
        ("Nora was 2 years old.", "2"),
    ] {
        let doc = read(text);
        let ages: Vec<_> = doc
            .attributes
            .iter()
            .filter(|a| a.attribute == "age")
            .map(|a| &text[a.value_span[0]..a.value_span[1]])
            .collect();
        assert_eq!(ages, [value], "{text}");
    }
    let doc = read("Nora was 2 year old.");
    assert!(doc.attributes.is_empty(), "{:?}", doc.attributes);
}
