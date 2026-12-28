use super::{isolate_named_collisions, separate_conflicting_clusters};
use crate::joint::scene::{Passage, Source, Span};
use crate::{
    Analysis, CharacterMention, CharacterProfile, Dialogue, DialogueLine, DocumentAnalysis,
};
use crate::{Gender, MentionKind};

fn bytes(text: &str, surface: &str, occurrence: usize) -> Span {
    let (start, _) = text.match_indices(surface).nth(occurrence).unwrap();
    [start, start + surface.len()]
}

fn mention(text: &str, surface: &str, occurrence: usize, id: &str) -> CharacterMention {
    CharacterMention {
        id: id.to_owned(),
        kind: MentionKind::Name,
        span: bytes(text, surface, occurrence),
        confidence: None,
    }
}

fn profile(id: &str, aliases: &[&str], gender: Option<Gender>) -> CharacterProfile {
    CharacterProfile {
        id: id.to_owned(),
        aliases: aliases.iter().map(|alias| (*alias).to_owned()).collect(),
        gender,
        family: Vec::new(),
    }
}

fn passage<'a>(
    source: &'a Source<'a>,
    characters: Vec<CharacterProfile>,
    mentions: Vec<CharacterMention>,
    lines: Vec<DialogueLine>,
) -> Passage<'a> {
    let document = DocumentAnalysis {
        analysis: Analysis {
            candidates: Vec::new(),
            aggregates: Vec::new(),
            conflicts: Vec::new(),
        },
        characters,
        mentions,
        timeline: Vec::new(),
        events: Vec::new(),
        knowledge: Vec::new(),
        dialogue: Dialogue::from_lines(lines),
        locks: Vec::new(),
        transfers: Vec::new(),
        attributes: Vec::new(),
        propositions: Vec::new(),
        proposition_links: Vec::new(),
        story: Default::default(),
    };
    Passage::new(source, &document).unwrap()
}

fn linked(clusters: &[Vec<Span>], a: Span, b: Span) -> bool {
    clusters
        .iter()
        .any(|cluster| cluster.contains(&a) && cluster.contains(&b))
}

#[test]
fn transitive_external_chain_keeps_distinct_full_names_apart() {
    let text = "Élizabeth Bennet said she would wait. The woman urged her onward. Jane Bennet said she would go.";
    let source = Source::new(text);
    let span = |name, nth| source.span(bytes(text, name, nth)).unwrap();
    let liz = span("Élizabeth Bennet", 0);
    let jane = span("Jane Bennet", 0);
    let first_she = span("she", 0);
    let second_she = span("she", 1);
    let passage = passage(
        &source,
        vec![
            profile("elizabeth", &["Élizabeth Bennet"], Some(Gender::Feminine)),
            profile("jane", &["Jane Bennet"], Some(Gender::Feminine)),
        ],
        vec![
            mention(text, "Élizabeth Bennet", 0, "elizabeth"),
            mention(text, "Jane Bennet", 0, "jane"),
        ],
        Vec::new(),
    );
    let mut clusters = vec![vec![
        liz,
        first_she,
        span("The woman", 0),
        span("her", 0),
        jane,
        second_she,
    ]];

    separate_conflicting_clusters(&passage, &mut clusters);

    assert!(linked(&clusters, liz, first_she));
    assert!(linked(&clusters, jane, second_she));
    assert!(!linked(&clusters, liz, jane));
    assert!(!linked(&clusters, first_she, second_she));
}

#[test]
fn opposite_titles_split_even_when_the_reader_reuses_one_id() {
    let text =
        "Mr. Bennet arrived. She waved. Mrs. Bennet followed. He waited. Bennet looked back.";
    let source = Source::new(text);
    let span = |name, nth| source.span(bytes(text, name, nth)).unwrap();
    let mut passage = passage(
        &source,
        vec![profile(
            "bennet",
            &["Mr. Bennet", "Mrs. Bennet", "Bennet"],
            None,
        )],
        vec![
            mention(text, "Mr. Bennet", 0, "bennet"),
            mention(text, "Mrs. Bennet", 0, "bennet"),
            mention(text, "Bennet", 2, "bennet"),
        ],
        Vec::new(),
    );

    isolate_named_collisions(&mut passage, &Default::default());

    let [mr, mrs, surname] = &passage.raw_mentions[..] else {
        panic!("expected three mentions")
    };
    assert_ne!(mr.id, mrs.id);
    assert_eq!(passage.profiles[&mr.id].gender, Some(Gender::Masculine));
    assert_eq!(passage.profiles[&mrs.id].gender, Some(Gender::Feminine));
    assert_eq!(mr.kind, MentionKind::Name);
    assert_eq!(mrs.kind, MentionKind::Name);
    assert_ne!(surname.kind, MentionKind::Name);

    let he = span("He", 0);
    let she = span("She", 0);
    let mut clusters = vec![vec![mr.span, she, mrs.span, he, surname.span]];
    separate_conflicting_clusters(&passage, &mut clusters);
    assert!(linked(&clusters, mr.span, he));
    assert!(linked(&clusters, mrs.span, she));
    assert!(!linked(&clusters, mr.span, she));
    assert!(!linked(&clusters, mrs.span, he));
}

#[test]
fn a_repeated_role_cannot_join_named_characters_across_scenes() {
    let text = "Ada Wood, the doctor, called.\n\n\nNora Bell, the doctor, answered.";
    let source = Source::new(text);
    let span = |name, nth| source.span(bytes(text, name, nth)).unwrap();
    let ada = span("Ada Wood", 0);
    let nora = span("Nora Bell", 0);
    let first_role = span("the doctor", 0);
    let second_role = span("the doctor", 1);
    let passage = passage(
        &source,
        vec![
            profile("ada", &["Ada Wood"], None),
            profile("nora", &["Nora Bell"], None),
        ],
        vec![
            mention(text, "Ada Wood", 0, "ada"),
            mention(text, "Nora Bell", 0, "nora"),
        ],
        Vec::new(),
    );
    assert_ne!(passage.scene(ada[0]), passage.scene(nora[0]));
    let mut clusters = vec![vec![ada, first_role, nora, second_role]];

    separate_conflicting_clusters(&passage, &mut clusters);

    assert!(linked(&clusters, ada, first_role));
    assert!(linked(&clusters, nora, second_role));
    assert!(!linked(&clusters, ada, nora));
    assert!(!linked(&clusters, first_role, second_role));
}

#[test]
fn narrated_first_person_does_not_absorb_independently_tagged_quote_speakers() {
    let text = "I opened the door. My coat hung beside it. Ada Reed said, “I will wait.” Nora Mills said, “I will leave.”";
    let source = Source::new(text);
    let span = |name, nth| source.span(bytes(text, name, nth)).unwrap();
    let ada = span("Ada Reed", 0);
    let nora = span("Nora Mills", 0);
    let narrative_i = span("I", 0);
    let narrative_my = span("My", 0);
    let ada_i = span("I", 1);
    let nora_i = span("I", 2);
    let line = |speaker: &str, quote: &str| DialogueLine {
        speaker: Some(speaker.to_owned()),
        listener: None,
        span: bytes(text, &format!("“{quote}”"), 0),
        spoken_spans: vec![bytes(text, quote, 0)],
        tag_span: None,
        supplied: false,
        confidence: None,
        listener_confidence: None,
        possible_speakers: Vec::new(),
    };
    let passage = passage(
        &source,
        vec![
            profile("ada", &["Ada Reed"], None),
            profile("nora", &["Nora Mills"], None),
        ],
        vec![
            mention(text, "Ada Reed", 0, "ada"),
            mention(text, "Nora Mills", 0, "nora"),
        ],
        vec![line("ada", "I will wait."), line("nora", "I will leave.")],
    );
    assert!(!passage.quoted(narrative_i[0]));
    assert!(passage.quoted(ada_i[0]));
    assert!(passage.quoted(nora_i[0]));
    let mut clusters = vec![vec![narrative_i, narrative_my, ada, ada_i, nora, nora_i]];

    separate_conflicting_clusters(&passage, &mut clusters);

    assert!(linked(&clusters, narrative_i, narrative_my));
    assert!(!linked(&clusters, narrative_i, ada_i));
    assert!(!linked(&clusters, narrative_i, nora_i));
    assert!(!linked(&clusters, ada_i, nora_i));
    assert!(!linked(&clusters, ada_i, nora));
    assert!(!linked(&clusters, nora_i, ada));
}

#[test]
fn a_reporting_colon_belongs_to_the_quote_it_introduces() {
    let text = "Lucy rose to her feet, exclaiming: “I refuse.” Miss Bartlett said, with more restraint: “We will see.”";
    let source = Source::new(text);
    let line = |quote: &str| DialogueLine {
        speaker: None,
        listener: None,
        span: bytes(text, &format!("“{quote}”"), 0),
        spoken_spans: vec![bytes(text, quote, 0)],
        tag_span: None,
        supplied: false,
        confidence: None,
        listener_confidence: None,
        possible_speakers: Vec::new(),
    };
    let mut passage = passage(
        &source,
        vec![
            profile("lucy", &["Lucy"], None),
            profile("bartlett", &["Miss Bartlett"], None),
        ],
        vec![
            mention(text, "Lucy", 0, "lucy"),
            mention(text, "Miss Bartlett", 0, "bartlett"),
        ],
        vec![line("I refuse."), line("We will see.")],
    );
    assert_eq!(passage.name_tag(0), Some("bartlett"));
    passage.directional_tags = true;
    assert_eq!(passage.name_tag(0), Some("lucy"));
}

#[test]
fn narrator_and_reporting_roles_are_bound_before_encoding() {
    let text = "My name is Éva Reed. I waited.\n\n\n\
        “I will wait,” said the General.\n\n\n\
        Grandmother replied, “I agree.”\n\n\n\
        “I object,” added Mlle. Blanche.\n\n\n\
        “I insist,” mlle said.\n\n\n\
        The General left. Grandmother stayed. I went on: “Come in.”";
    let source = Source::new(text);
    let document = crate::analyze_document(text, &Default::default()).unwrap();
    let mut passage = Passage::new(&source, &document).unwrap();
    passage.directional_tags = true;
    passage.expand(true);
    crate::joint::prepare_identities(
        &mut passage,
        &Default::default(),
        &Default::default(),
        true,
        true,
    );
    let narrator = passage.narrator.as_deref().unwrap();
    assert_eq!(narrator, "éva_reed");
    let utterances = passage
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| (source.part(line.span), passage.anchor(i).unwrap_or("")))
        .collect::<Vec<_>>();
    assert_eq!(utterances.len(), 5, "{utterances:?}");
    assert_eq!(utterances[0].1, "general", "{utterances:?}");
    assert_eq!(utterances[1].1, "grandmother", "{utterances:?}");
    assert_eq!(utterances[2].1, utterances[3].1, "{utterances:?}");
    assert!(passage.profiles[utterances[2].1]
        .aliases
        .iter()
        .any(|s| s == "Mlle. Blanche"));
    assert_eq!(utterances[4].1, narrator, "{utterances:?}");
    for (surface, id) in [
        ("My", narrator),
        ("I waited", narrator),
        ("I went", narrator),
        ("the General", "general"),
        ("The General", "general"),
    ] {
        let mut span = source.span(bytes(text, surface, 0)).unwrap();
        if surface.starts_with("I ") {
            span[1] = span[0] + 1;
        }
        assert_eq!(passage.fixed[&span].0, id);
    }
    for i in text
        .match_indices("“I")
        .map(|(index, _)| source.span([index + 3, index + 4]).unwrap())
    {
        assert!(!passage.fixed.contains_key(&i));
    }
}

#[test]
fn whoever_the_story_names_is_not_the_one_who_tells_it() {
    // Three times somebody calls out a name next to a line of the narrator's.
    let turn = "“Hurry, Hastings.”\n\n“I am coming,” I said.\n\n";
    for (narration, teller) in [("", "hastings"), ("Hastings left. ", "narrator")] {
        let text = format!("{}{}", narration.repeat(3), turn.repeat(3));
        let source = Source::new(&text);
        let mut lines = Vec::new();
        for i in 0..3 {
            for (quote, speaker, listener) in [
                ("Hurry, Hastings.", None, Some("hastings")),
                ("I am coming,", Some("narrator"), None),
            ] {
                let spoken = bytes(&text, quote, i);
                lines.push(DialogueLine {
                    speaker: speaker.map(str::to_owned),
                    listener: listener.map(str::to_owned),
                    span: [spoken[0] - '“'.len_utf8(), spoken[1] + '”'.len_utf8()],
                    spoken_spans: vec![spoken],
                    tag_span: None,
                    supplied: false,
                    confidence: None,
                    listener_confidence: None,
                    possible_speakers: Vec::new(),
                });
            }
        }
        let uses = text.matches("Hastings").count();
        let mut passage = passage(
            &source,
            vec![
                profile("hastings", &["Hastings"], None),
                profile("narrator", &[], None),
            ],
            (0..uses)
                .map(|i| mention(&text, "Hastings", i, "hastings"))
                .collect(),
            lines,
        );
        crate::joint::prepare_identities(
            &mut passage,
            &Default::default(),
            &Default::default(),
            true,
            true,
        );
        assert_eq!(passage.narrator.as_deref(), Some(teller));
    }
}

#[test]
fn ambiguous_bare_title_never_merges_named_speakers() {
    let text = "“Yes,” said Mlle. Blanche. Mlle. Polina replied, “No.”\n\n\nMlle waited.";
    let mut document = crate::analyze_document(text, &Default::default()).unwrap();
    let anchors = crate::joint::prepare_roster(text, &mut document, Default::default()).unwrap();
    assert_eq!(anchors.len(), 2);
    let [Some(blanche), Some(polina)] = &anchors[..] else {
        panic!("{anchors:?}")
    };
    assert_ne!(blanche, polina);
    assert!(document
        .mentions
        .iter()
        .filter(|m| m.span == bytes(text, "Mlle", 2))
        .all(|m| &m.id != blanche && &m.id != polina));
}

#[test]
fn every_explicit_speaker_fits_a_long_window_roster() {
    use tokenizers::models::wordlevel::WordLevel;
    use tokenizers::pre_tokenizers::whitespace::WhitespaceSplit;
    use tokenizers::Tokenizer;

    let mut tokenizer = Tokenizer::new(
        WordLevel::builder()
            .vocab([(String::from("[UNK]"), 0)].into_iter().collect())
            .unk_token("[UNK]".to_owned())
            .build()
            .unwrap(),
    );
    tokenizer.with_pre_tokenizer(Some(WhitespaceSplit));
    for count in [23usize, 24, 25] {
        let mut text = String::new();
        let mut characters = Vec::new();
        let mut mentions = Vec::new();
        let mut lines = Vec::new();
        for i in 0..count {
            let name = format!("Speaker{}", char::from(b'A' + i as u8));
            let start = text.len();
            text.push_str(&format!("“Yes,” said {name}. "));
            let span = [start, start + "“Yes,”".len()];
            characters.push(profile(&name, &[&name], None));
            mentions.push(mention(&text, &name, 0, &name));
            lines.push(DialogueLine {
                speaker: None,
                listener: None,
                span,
                spoken_spans: vec![span],
                tag_span: None,
                supplied: false,
                confidence: None,
                listener_confidence: None,
                possible_speakers: Vec::new(),
            });
        }
        let source = Source::new(&text);
        let mut passage = passage(&source, characters, mentions, lines);
        crate::joint::prepare_identities(
            &mut passage,
            &Default::default(),
            &Default::default(),
            true,
            true,
        );
        let scenes = passage
            .expand_and_encode(
                &tokenizer,
                super::super::scene::LONG_TOKENS,
                512,
                false,
                None,
                None,
            )
            .unwrap();
        assert_eq!(scenes.len(), count.div_ceil(24));
        assert_eq!(
            scenes
                .iter()
                .flat_map(|s| s.turns.iter().copied())
                .collect::<Vec<_>>(),
            (0..count).collect::<Vec<_>>()
        );
        for scene in scenes {
            assert!(scene.roster.len() <= 24);
            assert!(scene.cue.chunks_exact(3).all(|cue| !cue[0] && !cue[1]));
            for (row, &turn) in scene.turns.iter().enumerate() {
                let id = passage.anchor(turn).unwrap();
                let col = scene
                    .roster
                    .iter()
                    .position(|candidate| candidate == id)
                    .unwrap();
                assert!(scene.cue[(row * scene.roster.len() + col) * 3 + 2]);
            }
        }
    }
}

#[test]
fn a_salutation_is_not_part_of_the_addressed_name() {
    let text =
        "Dear Anne, I hope you are well. Anne Morley wrote back. Dear Clara, Anne Morley writes.";
    let source = Source::new(text);
    let mut passage = passage(
        &source,
        vec![profile(
            "anne",
            &["Anne Morley", "Dear Anne"],
            Some(Gender::Feminine),
        )],
        vec![
            mention(text, "Dear Anne", 0, "anne"),
            mention(text, "Anne Morley", 0, "anne"),
            mention(text, "Anne Morley", 1, "anne"),
        ],
        Vec::new(),
    );

    isolate_named_collisions(&mut passage, &Default::default());

    assert_eq!(passage.profiles.len(), 1);
    assert_eq!(passage.profiles["anne"].aliases.len(), 2);
}
