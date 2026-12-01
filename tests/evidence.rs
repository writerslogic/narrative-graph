use narrative_graph::{
    analyze_document, CastMember, DocumentAnalysis, Language, LockState, Options,
};

fn member(id: &str, aliases: &[&str]) -> CastMember {
    CastMember {
        id: id.into(),
        aliases: aliases.iter().map(|a| a.to_string()).collect(),
    }
}

fn speakers<'a>(doc: &'a DocumentAnalysis, text: &'a str) -> Vec<(Option<&'a str>, Option<&'a str>)> {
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

#[test]
fn a_tag_span_covers_the_tag_that_names_the_speaker() {
    let text = "“Bring the lamp,” said Elena to Marco.\n\n“Why not?” asked Marco.\n\n“It is dark.”";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let lines = speakers(&doc, text);
    assert_eq!(lines[..2], [(Some("elena"), Some("said Elena to Marco")), (Some("marco"), Some("asked Marco"))]);
    // The last line's speaker comes from turn-taking, which no tag states.
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[2].1, None, "{lines:?}");
}

#[test]
fn chinese_tags_cover_the_speaker_and_the_speech_verb() {
    let text = "林舟對沈夏說：「走吧！」沈夏道：「好。」";
    let opts = Options {
        aliases: [("林舟".into(), "linzhou".into()), ("沈夏".into(), "shenxia".into())].into(),
        language: Language::Chinese,
        ..Options::default()
    };
    let doc = analyze_document(text, &opts).unwrap();
    assert_eq!(
        speakers(&doc, text),
        [(Some("linzhou"), Some("林舟對沈夏說")), (Some("shenxia"), Some("沈夏道"))]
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
    let opts = Options {
        cast: vec![
            member("anton_voss", &["Anton Voss", "Voss"]),
            member("edward", &["Edward"]),
            member("okafor", &["Mr. Okafor"]),
        ],
        ..Options::default()
    };
    let doc = analyze_document(text, &opts).unwrap();
    assert_eq!(
        speakers(&doc, text),
        [
            (Some("anton_voss"), Some("asked Mr. Voss")),
            (Some("edward"), Some("said Ned")),
            (Some("okafor"), Some("said Mr. Okafor")),
            // Dev is no member, so the line has no speaker in the cast.
            (None, None),
        ]
    );
    let characters = ids(&doc);
    for id in ["anton_voss", "edward", "okafor", "dev"] {
        assert!(characters.contains(&id), "{characters:?}");
    }
    assert!(!characters.contains(&"ned"), "{characters:?}");

    let open = analyze_document(text, &Options::default()).unwrap();
    assert_eq!(open.dialogue.lines[3].speaker.as_deref(), Some("dev"));
}

#[test]
fn an_author_corrects_identities_with_names_the_output_shows() {
    let joined = "Ned lit the lamp. Edward watched.\n\n“Ready?” said Ned.\n\n“Yes,” said Edward.";
    let doc = analyze_document(joined, &Options::default()).unwrap();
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
    let lines: Vec<_> = split.dialogue.lines.iter().map(|l| l.speaker.as_deref()).collect();
    assert_eq!(lines, [Some("ned"), Some("edward")]);
    assert!(ids(&split).contains(&"ned") && ids(&split).contains(&"edward"));

    let apart = "Jo lit the lamp. Josephine watched.\n\n“Ready?” said Jo.\n\n“Yes,” said Josephine.";
    let doc = analyze_document(apart, &Options::default()).unwrap();
    assert!(ids(&doc).contains(&"jo") && ids(&doc).contains(&"josephine"));
    let merged = analyze_document(
        apart,
        &Options {
            cast: vec![member("josephine", &["Jo", "Josephine"])],
            ..Options::default()
        },
    )
    .unwrap();
    let lines: Vec<_> = merged.dialogue.lines.iter().map(|l| l.speaker.as_deref()).collect();
    assert_eq!(lines, [Some("josephine"), Some("josephine")]);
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
    let doc = analyze_document(text, &Options::default()).unwrap();
    let locks: Vec<_> = doc
        .locks
        .iter()
        .map(|l| (l.state, l.actor.as_deref(), l.object.as_str(), &text[l.object_span[0]..l.object_span[1]]))
        .collect();
    assert_eq!(
        locks,
        [
            (LockState::Locked, Some("elena"), "study door", "the study door"),
            (LockState::Unlocked, None, "drawer", "The drawer"),
        ]
    );
    let transfers: Vec<_> = doc
        .transfers
        .iter()
        .map(|t| (t.giver.as_str(), t.receiver.as_str(), t.object.as_str(), &text[t.trigger[0]..t.trigger[1]]))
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
        .map(|a| (a.subject.as_str(), a.attribute.as_str(), a.value.as_str(), &text[a.value_span[0]..a.value_span[1]]))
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
    let doc = analyze_document(text, &Options::default()).unwrap();
    assert!(doc.locks.is_empty(), "{:?}", doc.locks);
    assert!(doc.transfers.is_empty(), "{:?}", doc.transfers);
    assert!(doc.attributes.is_empty(), "{:?}", doc.attributes);
}

#[test]
fn joined_names_rename_their_evidence() {
    let text = "Nora met Ned and Edward. Ned locked the gate. Edward gave Nora the key. Ned had grey eyes.";
    let doc = analyze_document(text, &Options::default()).unwrap();
    let actors: Vec<_> = doc
        .locks
        .iter()
        .filter_map(|l| l.actor.as_deref())
        .chain(doc.transfers.iter().map(|t| t.giver.as_str()))
        .chain(doc.attributes.iter().map(|a| a.subject.as_str()))
        .collect();
    assert_eq!(actors, ["ned", "ned", "ned"]);
}
