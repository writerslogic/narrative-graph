//! German pack. All names and sentences are invented.
use narrative_graph::{
    analyze_document, extract_candidate_triples, DocumentAnalysis, Gender, Language, MentionKind,
    Options, TripleCandidate,
};

fn opts() -> Options {
    Options {
        language: Language::German,
        ..Options::default()
    }
}

fn extract(text: &str) -> Vec<TripleCandidate> {
    extract_candidate_triples(text, &opts()).expect("extraction failed")
}

fn analyze(text: &str) -> DocumentAnalysis {
    analyze_document(text, &opts()).expect("analysis failed")
}

fn has(c: &[TripleCandidate], s: &str, r: &str, o: &str) -> bool {
    c.iter()
        .any(|t| t.subject == s && t.relation == r && t.object == o)
}

fn speakers(text: &str) -> Vec<Option<String>> {
    analyze(text)
        .dialogue
        .lines
        .iter()
        .map(|line| line.speaker.clone())
        .collect()
}

fn mention_ids(text: &str) -> Vec<String> {
    analyze(text).mentions.into_iter().map(|m| m.id).collect()
}

#[test]
fn kinship_nouns_yield_their_relation() {
    for (text, s, r, o) in [
        (
            "Anna ist die Schwester von Max.",
            "anna",
            "sister_of",
            "max",
        ),
        (
            "Bruno ist der Vater von Lena.",
            "bruno",
            "father_of",
            "lena",
        ),
        ("Rosa ist die Mutter von Tom.", "rosa", "mother_of", "tom"),
        (
            "Rosa ist die Großmutter von Tom.",
            "rosa",
            "grandmother_of",
            "tom",
        ),
        (
            "Bruno war der Großvater von Lena.",
            "bruno",
            "grandfather_of",
            "lena",
        ),
        ("Ulf war der Onkel von Max.", "ulf", "uncle_of", "max"),
        (
            "Marta ist die Ehefrau von Bruno.",
            "marta",
            "wife_of",
            "bruno",
        ),
        ("Bruno ist der Sohn von Rosa.", "bruno", "son_of", "rosa"),
        (
            "Lena ist die Tochter von Rosa.",
            "lena",
            "daughter_of",
            "rosa",
        ),
        (
            "Max, der Bruder von Anna, kam spät.",
            "max",
            "brother_of",
            "anna",
        ),
        (
            "Anna, die Schwester von Max, kam spät.",
            "anna",
            "sister_of",
            "max",
        ),
    ] {
        let c = extract(text);
        assert_eq!(c.len(), 1, "{text:?} yielded {c:?}");
        assert!(has(&c, s, r, o), "{text:?} yielded {c:?}");
    }
}

#[test]
fn a_negated_kinship_claim_is_not_asserted() {
    assert!(extract("Anna ist nicht die Schwester von Max.").is_empty());
}

#[test]
fn plural_kinship_and_marriage_phrases_yield_a_triple() {
    let c = extract("Anna und Max sind Geschwister.");
    assert!(
        has(&c, "anna", "sibling_of", "max") || has(&c, "max", "sibling_of", "anna"),
        "{c:?}"
    );
    for text in ["Anna heiratete Max.", "Anna ist verheiratet mit Max."] {
        let c = extract(text);
        assert!(
            has(&c, "anna", "spouse_of", "max"),
            "{text:?} yielded {c:?}"
        );
    }
}

#[test]
fn verb_rules_yield_work_and_mentoring() {
    for text in [
        "Max arbeitet bei Brandt.",
        "Max, der bei Brandt arbeitet, kam spät.",
    ] {
        let c = extract(text);
        assert!(
            has(&c, "max", "works_at", "brandt"),
            "{text:?} yielded {c:?}"
        );
    }
    assert!(has(&extract("Anna mentort Max."), "anna", "mentors", "max"));
}

#[test]
fn speech_verbs_attribute_german_quotes() {
    for (text, expected) in [
        (
            "„Komm her“, sagte Max. „Warum?“, fragte Anna.",
            ["max", "anna"],
        ),
        (
            "»Komm her«, sagte Max. »Warum?«, fragte Anna.",
            ["max", "anna"],
        ),
    ] {
        assert_eq!(
            speakers(text),
            expected.map(|name| Some(name.to_string())),
            "{text:?}"
        );
    }
}

#[test]
fn a_verb_second_tag_attributes_the_quote_after_it() {
    let text = "Anna sagte: „Komm mit.“\n\nLukas fragte: „Wohin?“";
    assert_eq!(
        speakers(text),
        [Some("anna".to_string()), Some("lukas".to_string())]
    );
}

#[test]
fn nested_single_quotes_stay_in_the_speakers_line() {
    let text = "„Er sagte ‚Nie wieder‘ und ging“, flüsterte Lukas.";
    assert_eq!(speakers(text), [Some("lukas".to_string())]);
}

#[test]
fn honorific_names_are_one_character_with_gender() {
    let doc = analyze("Herr Duarte sah Frau Ibsen. Fräulein Inge kam. Doktor Brandt ging.");
    let gender = |id: &str| {
        doc.characters
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} missing"))
            .gender
    };
    assert_eq!(gender("herr_duarte"), Some(Gender::Masculine));
    assert_eq!(gender("frau_ibsen"), Some(Gender::Feminine));
    assert_eq!(gender("fräulein_inge"), Some(Gender::Feminine));
}

#[test]
fn a_subject_pronoun_resolves_by_gender() {
    for (text, id) in [
        ("Herr Duarte sah Frau Ibsen. Sie lächelte.", "frau_ibsen"),
        ("Frau Ibsen sah Herr Duarte. Er lächelte.", "herr_duarte"),
    ] {
        let pronouns: Vec<_> = analyze(text)
            .mentions
            .into_iter()
            .filter(|m| m.kind == MentionKind::Pronoun)
            .map(|m| m.id)
            .collect();
        assert_eq!(pronouns, [id], "{text:?}");
    }
}

#[test]
fn common_nouns_are_not_characters_but_names_are() {
    let text = "Anna öffnete die Tür und trat in das Haus. Im Flur stand ein alter Mann mit \
                dem Hut in der Hand. „Guten Abend“, sagte Anna. „Ist Lukas schon da?“\n\n\
                Die Frau des Wirtes brachte Wasser und Brot. Am Abend kam Lukas mit seiner \
                Mutter zum Bahnhof. Der Kutscher, der Bäcker und die alte Frau warteten vor \
                dem Haus. Annas Bruder Lukas schwieg.";
    let ids = mention_ids(text);
    for noun in [
        "tür", "haus", "mann", "hut", "hand", "abend", "frau", "mutter", "bahnhof", "flur",
        "kutscher", "bäcker", "wasser", "brot", "wirtes", "bruder",
    ] {
        assert!(
            !ids.iter().any(|id| id.split('_').any(|part| part == noun)),
            "{noun} became a mention: {ids:?}"
        );
    }
    for name in ["anna", "lukas"] {
        assert!(ids.iter().any(|id| id == name), "{name} missing: {ids:?}");
    }
    assert!(
        ids.iter().all(|id| id == "anna" || id == "lukas"),
        "{ids:?}"
    );
}

#[test]
fn english_pack_is_unchanged_by_the_german_pack() {
    let en = extract_candidate_triples("Anna is Max's sister.", &Options::default()).unwrap();
    assert!(has(&en, "anna", "sister_of", "max"));
    assert!(extract("Anna is Max's sister.").is_empty());
}

#[test]
fn bcp47_tags_select_the_reader() {
    for (tag, language) in [
        ("de", Some(Language::German)),
        ("de-AT", Some(Language::German)),
        ("DE_ch", Some(Language::German)),
        ("german", Some(Language::German)),
        ("es", Some(Language::Spanish)),
        ("tr", None),
        ("d", None),
    ] {
        assert_eq!(Language::from_tag(tag), language, "{tag:?}");
    }
    assert_eq!(Language::German.tag(), "de");
}

#[test]
fn german_section_labels_are_headings_not_names() {
    for heading in [
        "Kapitel 3",
        "KAPITEL IV",
        "Erstes Kapitel",
        "Prolog",
        "Epilog",
        "Vorwort",
        "Anhang",
        "Teil 2",
    ] {
        let text = format!("{heading}\n\nAnna öffnete die Tür. Lukas sah sie an.\n\n");
        let ids = mention_ids(&text);
        assert!(
            ids.iter().all(|id| id == "anna" || id == "lukas"),
            "{heading:?}: {ids:?}"
        );
        assert!(ids.contains(&"anna".to_string()), "{heading:?}: {ids:?}");
    }
}

#[test]
fn a_name_keeps_its_final_s_before_a_noun_unless_the_text_names_it_without() {
    let ids = mention_ids("Thomas Mann las die Zeitung. Thomas lachte.");
    assert!(ids.iter().any(|id| id == "thomas"), "{ids:?}");
    assert!(!ids.iter().any(|id| id == "thoma"), "{ids:?}");
}

#[test]
fn a_name_ending_in_s_stays_apart_from_its_stem_outside_the_genitive() {
    let ids = mention_ids("Andreas und Andrea gingen. Andreas lachte. Andrea weinte.");
    assert!(ids.iter().any(|id| id == "andreas"), "{ids:?}");
    assert!(ids.iter().any(|id| id == "andrea"), "{ids:?}");
}

#[test]
fn a_pronoun_tag_names_the_speaker_from_the_narration() {
    for text in [
        "Frau Weber kam herein. \u{bb}Nein\u{ab}, sagte sie.\n",
        "Frau Weber kam herein.\n\n\u{bb}Nein\u{ab}, sagte sie.\n",
    ] {
        assert_eq!(speakers(text), [Some("frau_weber".to_string())], "{text:?}");
    }
}

#[test]
fn speech_spans_close_with_the_german_marks() {
    let text = "„Komm mit“, sagte Lena. Sie ging. »Wohin?« fragte Jonas leise.";
    let spoken: Vec<&str> = narrative_graph::speech_spans(text, &opts())
        .unwrap()
        .into_iter()
        .map(|[from, to]| &text[from..to])
        .collect();
    assert_eq!(spoken, ["„Komm mit“", "»Wohin?«"]);
}
