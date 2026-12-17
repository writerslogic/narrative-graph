//! Italian pack. All names and sentences are invented.
use narrative_graph::{
    analyze_document, extract_candidate_triples, DocumentAnalysis, Gender, Language, MentionKind,
    Options, TripleCandidate,
};

fn opts() -> Options {
    Options {
        language: Language::Italian,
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

fn some(names: &[&str]) -> Vec<Option<String>> {
    names.iter().map(|n| Some(n.to_string())).collect()
}

#[test]
fn kinship_nouns_yield_their_relation() {
    for (text, s, r, o) in [
        (
            "Elena è la sorella di Marco.",
            "elena",
            "sister_of",
            "marco",
        ),
        ("Bruno è il padre di Lucia.", "bruno", "father_of", "lucia"),
        (
            "Rosa è la madre di Tommaso.",
            "rosa",
            "mother_of",
            "tommaso",
        ),
        (
            "Rosa è la nonna di Tommaso.",
            "rosa",
            "grandmother_of",
            "tommaso",
        ),
        ("Ivo era lo zio di Marco.", "ivo", "uncle_of", "marco"),
        ("Marta è la moglie di Bruno.", "marta", "wife_of", "bruno"),
        ("Bruno è il figlio di Rosa.", "bruno", "son_of", "rosa"),
        (
            "Bruno è il marito di Marta.",
            "bruno",
            "husband_of",
            "marta",
        ),
        (
            "Elena, la sorella di Marco, arrivò tardi.",
            "elena",
            "sister_of",
            "marco",
        ),
    ] {
        let c = extract(text);
        assert_eq!(c.len(), 1, "{text:?} yielded {c:?}");
        assert!(has(&c, s, r, o), "{text:?} yielded {c:?}");
    }
}

#[test]
fn a_negated_kinship_claim_is_not_asserted() {
    assert!(extract("Elena non è la sorella di Marco.").is_empty());
}

#[test]
fn plural_kinship_and_marriage_phrases_yield_a_triple() {
    let c = extract("Elena e Marco sono fratelli.");
    assert!(has(&c, "elena", "sibling_of", "marco") || has(&c, "elena", "brother_of", "marco"));
    for text in [
        "Elena sposò Marco.",
        "Elena si è sposata con Marco.",
        "Elena è sposata con Marco.",
    ] {
        assert!(
            has(&extract(text), "elena", "spouse_of", "marco"),
            "{text:?}"
        );
    }
}

#[test]
fn verb_rules_yield_work_and_mentoring() {
    for text in [
        "Marco lavora per l'Archivio.",
        "Marco lavora presso l'Archivio.",
        "Marco, che lavora presso l'Archivio, arrivò.",
    ] {
        assert!(
            extract(text)
                .iter()
                .any(|t| t.subject == "marco" && t.relation == "works_at"),
            "{text:?}"
        );
    }
    assert!(has(
        &extract("Elena fa da mentore a Marco."),
        "elena",
        "mentors",
        "marco"
    ));
}

#[test]
fn speech_verbs_attribute_guillemet_quotes() {
    let text = "«Vieni qui», disse Marco. «Perché?», chiese Elena.";
    assert_eq!(speakers(text), some(&["marco", "elena"]));
}

#[test]
fn speech_verbs_attribute_curly_quotes() {
    let text = "“Non voglio”, rispose Elena. “Allora vado”, gridò Marco.";
    assert_eq!(speakers(text), some(&["elena", "marco"]));
}

#[test]
fn em_dash_turns_attribute_the_tag_between_dashes() {
    let text = "— Vieni qui — disse Marco.\n— Perché no — chiese Elena.\n\
                — Perché sì — aggiunse Marco — e basta.\n";
    assert_eq!(speakers(text), some(&["marco", "elena", "marco"]));
}

#[test]
fn honorific_names_are_one_character_with_gender() {
    let doc = analyze(
        "Il Sig. Duarte vide la Sig.ra Ibanez. Donna Ines arrivò. Don Matteo uscì. \
         La Dott.ssa Riva sorrise. Il Dott. Serra tacque.",
    );
    let gender = |id: &str| {
        doc.characters
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} missing in {:?}", doc.characters))
            .gender
    };
    assert_eq!(gender("sig_duarte"), Some(Gender::Masculine));
    assert_eq!(gender("sig.ra_ibanez"), Some(Gender::Feminine));
    assert_eq!(gender("donna_ines"), Some(Gender::Feminine));
    assert_eq!(gender("don_matteo"), Some(Gender::Masculine));
    assert_eq!(gender("dott.ssa_riva"), Some(Gender::Feminine));
    assert_eq!(gender("dott_serra"), Some(Gender::Masculine));
}

#[test]
fn a_subject_pronoun_resolves_by_gender() {
    for (text, id) in [
        (
            "Il Sig. Duarte vide la Signora Ibanez. Lei sorrise.",
            "signora_ibanez",
        ),
        (
            "La Signora Ibanez vide il Sig. Duarte. Lui sorrise.",
            "sig_duarte",
        ),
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
fn a_sentence_initial_article_is_not_a_name() {
    let doc = analyze("Il fratello di Marco arrivò. La madre di Elena uscì.");
    let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["marco", "elena"]);
}

#[test]
fn english_pack_is_unchanged_by_the_italian_pack() {
    let en = extract_candidate_triples("Elena is Marco's sister.", &Options::default()).unwrap();
    assert!(has(&en, "elena", "sister_of", "marco"));
    assert!(extract("Elena is Marco's sister.").is_empty());
}

#[test]
fn bcp47_tags_select_the_reader() {
    for (tag, language) in [
        ("it", Some(Language::Italian)),
        ("it-CH", Some(Language::Italian)),
        ("IT_it", Some(Language::Italian)),
        ("italian", Some(Language::Italian)),
        ("es-419", Some(Language::Spanish)),
        ("tr", None),
    ] {
        assert_eq!(Language::from_tag(tag), language, "{tag:?}");
    }
    assert_eq!(Language::Italian.tag(), "it");
}

#[test]
fn italian_section_labels_are_headings_not_names() {
    for heading in ["Capitolo 3", "CAPITOLO IV", "Prologo", "Epilogo", "Parte 2"] {
        let doc = analyze(&format!(
            "{heading}\n\nElena aprì la porta. Marco la guardò in silenzio.\n\nIvo arrivò.\n"
        ));
        let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
        assert!(
            !ids.iter()
                .any(|id| ["capitolo", "prologo", "epilogo", "parte"]
                    .iter()
                    .any(|w| id.contains(w))),
            "{heading:?}: {ids:?}"
        );
        assert!(ids.contains(&"ivo"), "{heading:?}: {ids:?}");
    }
}

#[test]
fn a_question_before_a_dash_tag_keeps_its_speaker() {
    let text = "— Perché? — chiese Elena.\n\n— Perché sì — rispose Marco.\n";
    assert_eq!(
        speakers(text),
        [Some("elena".to_string()), Some("marco".to_string())]
    );
}

#[test]
fn a_tag_after_a_comma_ends_the_turn() {
    let text = "— Non voglio, disse Elena. Poi uscì.\n— Allora vado, rispose Marco.\n";
    let doc = analyze(text);
    let lines = &doc.dialogue.lines;
    assert_eq!(speakers(text), some(&["elena", "marco"]));
    assert!(lines[0].span[1] < text.find("disse").unwrap(), "{lines:?}");
    // A clause after the verb is speech, not a tag.
    let text = "— Lo so, disse che veniva — rispose Marco.\n";
    let doc = analyze(text);
    assert_eq!(doc.dialogue.lines[0].speaker.as_deref(), Some("marco"));
    assert!(doc.dialogue.lines[0].span[1] > text.find("veniva").unwrap());
}

#[test]
fn a_pronoun_tag_names_the_speaker_from_the_narration() {
    let text = "La Sig.ra Riva entrò.\n\n— No — disse lei.\n";
    assert_eq!(speakers(text), some(&["sig.ra_riva"]));
}

#[test]
fn a_dash_that_ends_a_paragraph_closes_the_speech() {
    let text = "Il ragazzo gridava: — Babbo, aiutami! Non voglio morire! —\nPinocchio esitò e disse al ragazzo:\n— Mi daresti quattro soldi?";
    let spoken: Vec<&str> = narrative_graph::speech_spans(text, &opts())
        .unwrap()
        .into_iter()
        .map(|[from, to]| &text[from..to])
        .collect();
    assert_eq!(
        spoken,
        [
            "— Babbo, aiutami!",
            "Non voglio morire!",
            "— Mi daresti quattro soldi?"
        ]
    );
}
