//! Spanish pack. All names and sentences are invented.
use narrative_graph::{
    analyze_document, extract_candidate_triples, DocumentAnalysis, Gender, Language, MentionKind,
    Options, TripleCandidate,
};

fn opts() -> Options {
    Options {
        language: Language::Spanish,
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

#[test]
fn kinship_nouns_yield_their_relation() {
    for (text, s, r, o) in [
        (
            "Elena es la hermana de Marco.",
            "elena",
            "sister_of",
            "marco",
        ),
        ("Bruno es el padre de Lucía.", "bruno", "father_of", "lucía"),
        ("Rosa es la madre de Tomás.", "rosa", "mother_of", "tomás"),
        (
            "Rosa es la abuela de Tomás.",
            "rosa",
            "grandmother_of",
            "tomás",
        ),
        ("Iván era el tío de Marco.", "iván", "uncle_of", "marco"),
        ("Pía es la prima de Elena.", "elena", "cousin_of", "pía"),
        ("Marta es la esposa de Bruno.", "marta", "wife_of", "bruno"),
        ("Bruno es el hijo de Rosa.", "bruno", "son_of", "rosa"),
        (
            "Elena, la hermana de Marco, llegó tarde.",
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
    assert!(extract("Elena no es la hermana de Marco.").is_empty());
}

#[test]
fn plural_kinship_and_marriage_phrases_yield_a_triple() {
    assert!(
        has(
            &extract("Elena y Marco son hermanos."),
            "elena",
            "sibling_of",
            "marco"
        ) || has(
            &extract("Elena y Marco son hermanos."),
            "elena",
            "brother_of",
            "marco"
        )
    );
    assert!(has(
        &extract("Elena se casó con Marco."),
        "elena",
        "spouse_of",
        "marco"
    ));
}

#[test]
fn verb_rules_yield_work_and_mentoring() {
    assert!(has(
        &extract("Marco trabaja en el Archivo."),
        "marco",
        "works_at",
        "archivo"
    ));
    assert!(has(
        &extract("Marco, quien trabaja en el Archivo, llegó."),
        "marco",
        "works_at",
        "archivo"
    ));
    assert!(has(
        &extract("Elena mentorea a Marco."),
        "elena",
        "mentors",
        "marco"
    ));
}

#[test]
fn speech_verbs_attribute_guillemet_quotes() {
    let text = "«Ven aquí», dijo Marco. «¿Por qué?», preguntó Elena.";
    assert_eq!(
        speakers(text),
        [Some("marco".to_string()), Some("elena".to_string())]
    );
}

#[test]
fn speech_verbs_attribute_curly_quotes_and_verb_first_tags() {
    let text = "“No quiero”, respondió Elena. “Entonces me voy”, gritó Marco.";
    assert_eq!(
        speakers(text),
        [Some("elena".to_string()), Some("marco".to_string())]
    );
}

#[test]
fn honorific_names_are_one_character_with_gender() {
    let doc = analyze("El Sr. Duarte vio a la Sra. Ibáñez. Doña Inés llegó. Don Mateo salió.");
    let gender = |id: &str| {
        doc.characters
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} missing"))
            .gender
    };
    assert_eq!(gender("sr_duarte"), Some(Gender::Masculine));
    assert_eq!(gender("sra_ibáñez"), Some(Gender::Feminine));
    assert_eq!(gender("doña_inés"), Some(Gender::Feminine));
    assert_eq!(gender("don_mateo"), Some(Gender::Masculine));
}

#[test]
fn a_subject_pronoun_resolves_by_gender() {
    for (text, id) in [
        (
            "El Sr. Duarte vio a la Sra. Ibáñez. Ella sonrió.",
            "sra_ibáñez",
        ),
        ("La Sra. Ibáñez vio al Sr. Duarte. Él sonrió.", "sr_duarte"),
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
    let doc = analyze("El hermano de Marco llegó. La madre de Elena salió.");
    let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["marco", "elena"]);
}

#[test]
fn english_pack_is_unchanged_by_the_spanish_pack() {
    let en = extract_candidate_triples("Elena is Marco's sister.", &Options::default()).unwrap();
    assert!(has(&en, "elena", "sister_of", "marco"));
    assert!(extract("Elena is Marco's sister.").is_empty());
}

#[test]
fn bcp47_tags_select_the_reader() {
    for (tag, language) in [
        ("es", Some(Language::Spanish)),
        ("es-419", Some(Language::Spanish)),
        ("ES_mx", Some(Language::Spanish)),
        ("spanish", Some(Language::Spanish)),
        ("zh-Hant-TW", Some(Language::Chinese)),
        ("en-GB", Some(Language::English)),
        ("tr", None),
        ("", None),
        ("e", None),
    ] {
        assert_eq!(Language::from_tag(tag), language, "{tag:?}");
    }
    assert_eq!(Language::Spanish.tag(), "es");
}

#[test]
fn spanish_section_labels_are_headings_not_names() {
    let doc = analyze(
        "CAPÍTULO 1\n\nElena abrió la puerta. Marco la miró en silencio.\n\n\
         Prólogo\n\nInés llegó.\n",
    );
    let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
    assert!(
        !ids.iter()
            .any(|id| id.contains("prólogo") || id.contains("capítulo")),
        "{ids:?}"
    );
    assert!(ids.contains(&"inés"), "{ids:?}");
}

#[test]
fn raya_turns_are_attributed_to_the_tagged_speaker() {
    let text = "—Me voy —dijo Ana—. No vuelvo.\n\nBruno calló.\n\n—Quédate —respondió Bruno.\n";
    let doc = analyze(text);
    let lines = &doc.dialogue.lines;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0].speaker.as_deref(), Some("ana"));
    assert!(lines[0].span[1] > text.find("vuelvo").unwrap(), "{lines:?}");
    assert!(lines[1].span[0] > text.find("calló").unwrap());
    assert_eq!(lines[1].speaker.as_deref(), Some("bruno"));
}

#[test]
fn a_question_before_a_raya_tag_keeps_its_speaker() {
    let text = "—¿Por qué? —preguntó Ana.\n\n—Porque sí —respondió Bruno.\n";
    assert_eq!(
        speakers(text),
        [Some("ana".to_string()), Some("bruno".to_string())]
    );
}

#[test]
fn a_pronoun_tag_names_the_speaker_from_the_narration() {
    let text = "La Sra. Ibáñez entró.\n\n—No quiero —dijo ella.\n";
    assert_eq!(speakers(text), [Some("sra_ibáñez".to_string())]);
}

#[test]
fn a_turn_opens_after_a_colon_inside_a_sentence() {
    let text = "Mirando al pueblo, decía:\n—No volveré más. Ya acabó todo para mí.\nPensó de este modo: —A mí me pasa algo.";
    let spoken: Vec<&str> = narrative_graph::speech_spans(text, &opts())
        .unwrap()
        .into_iter()
        .map(|[from, to]| &text[from..to])
        .collect();
    assert_eq!(
        spoken,
        [
            "—No volveré más.",
            "Ya acabó todo para mí.",
            "—A mí me pasa algo."
        ]
    );
}
