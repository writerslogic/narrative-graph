//! Portuguese pack (European and Brazilian). All names and sentences are invented.
use narrative_graph::{
    analyze_document, extract_candidate_triples, DocumentAnalysis, Gender, Language, MentionKind,
    Options, TripleCandidate,
};

fn opts() -> Options {
    Options {
        language: Language::Portuguese,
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
            "Helena é a irmã de Marcos.",
            "helena",
            "sister_of",
            "marcos",
        ),
        ("Bruno é o pai de Lúcia.", "bruno", "father_of", "lúcia"),
        ("Rosa é a mãe de Tomás.", "rosa", "mother_of", "tomás"),
        ("Rosa é a avó de Tomás.", "rosa", "grandmother_of", "tomás"),
        ("Ivo era o tio de Marcos.", "ivo", "uncle_of", "marcos"),
        ("Pia é a prima de Helena.", "helena", "cousin_of", "pia"),
        ("Marta é a esposa de Bruno.", "marta", "wife_of", "bruno"),
        ("Bruno é o filho de Rosa.", "bruno", "son_of", "rosa"),
        (
            "Helena, a irmã de Marcos, chegou tarde.",
            "helena",
            "sister_of",
            "marcos",
        ),
    ] {
        let c = extract(text);
        assert_eq!(c.len(), 1, "{text:?} yielded {c:?}");
        assert!(has(&c, s, r, o), "{text:?} yielded {c:?}");
    }
}

#[test]
fn a_negated_kinship_claim_is_not_asserted() {
    assert!(extract("Helena não é a irmã de Marcos.").is_empty());
}

#[test]
fn plural_kinship_and_marriage_phrases_yield_a_triple() {
    let siblings = extract("Helena e Marcos são irmãos.");
    assert!(
        has(&siblings, "helena", "sibling_of", "marcos")
            || has(&siblings, "helena", "brother_of", "marcos"),
        "{siblings:?}"
    );
    for text in ["Helena casou-se com Marcos.", "Helena casou com Marcos."] {
        assert!(
            has(&extract(text), "helena", "spouse_of", "marcos"),
            "{text}"
        );
    }
}

#[test]
fn verb_rules_yield_work_and_mentoring() {
    for text in [
        "Marcos trabalha no Arquivo.",
        "Marcos trabalha em Arquivo.",
        "Marcos, que trabalha no Arquivo, chegou.",
    ] {
        assert!(
            has(&extract(text), "marcos", "works_at", "arquivo"),
            "{text}"
        );
    }
    assert!(has(
        &extract("Helena orienta Marcos."),
        "helena",
        "mentors",
        "marcos"
    ));
}

#[test]
fn speech_verbs_attribute_guillemet_quotes() {
    let text = "«Vem cá», disse Marcos. «Porquê?», perguntou Helena.";
    assert_eq!(
        speakers(text),
        [Some("marcos".to_string()), Some("helena".to_string())]
    );
}

#[test]
fn speech_verbs_attribute_curly_quotes_and_verb_first_tags() {
    let text = "“Não quero”, respondeu Helena. “Então vou-me embora”, gritou Marcos.";
    assert_eq!(
        speakers(text),
        [Some("helena".to_string()), Some("marcos".to_string())]
    );
}

#[test]
fn travessao_turns_are_attributed_to_the_tagged_speaker() {
    let text = "— Vou embora — disse Ana.\n— Fica — pediu Bruno.\n";
    assert_eq!(
        speakers(text),
        [Some("ana".to_string()), Some("bruno".to_string())]
    );
}

#[test]
fn a_travessao_turn_resumes_after_its_tag_and_ends_at_the_paragraph() {
    let text = "— Vou embora — disse Ana — e não volto. Adeus.\n\n\
                Bruno ficou calado.\n\n\
                — Espera — pediu Bruno.\n";
    let doc = analyze(text);
    let lines = &doc.dialogue.lines;
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0].speaker.as_deref(), Some("ana"));
    assert_eq!(lines[0].spoken_spans.len(), 2, "{lines:?}");
    assert!(lines[0].span[1] > text.find("Adeus").unwrap());
    assert!(lines[1].span[0] > text.find("calado").unwrap());
    assert_eq!(lines[1].speaker.as_deref(), Some("bruno"));
}

#[test]
fn genitive_contractions_link_kin_to_a_named_holder() {
    for (text, s, r, o) in [
        ("Rosa é a mãe do Tomás.", "rosa", "mother_of", "tomás"),
        ("Iná é a tia da Helena.", "iná", "aunt_of", "helena"),
        (
            "Marcos, o irmão da Helena, saiu.",
            "marcos",
            "brother_of",
            "helena",
        ),
    ] {
        assert!(has(&extract(text), s, r, o), "{text:?}");
    }
}

#[test]
fn honorific_names_are_one_character_with_gender() {
    let doc = analyze("O Sr. Duarte viu a Sra. Ibáñez. Dona Inês chegou. Dom Mateus saiu.");
    let gender = |id: &str| {
        doc.characters
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("{id} missing"))
            .gender
    };
    assert_eq!(gender("sr_duarte"), Some(Gender::Masculine));
    assert_eq!(gender("sra_ibáñez"), Some(Gender::Feminine));
    assert_eq!(gender("dona_inês"), Some(Gender::Feminine));
    assert_eq!(gender("dom_mateus"), Some(Gender::Masculine));
}

#[test]
fn a_subject_pronoun_resolves_by_gender() {
    for (text, id) in [
        ("O Sr. Duarte viu a Sra. Ibáñez. Ela sorriu.", "sra_ibáñez"),
        ("A Sra. Ibáñez viu o Sr. Duarte. Ele sorriu.", "sr_duarte"),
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
    let doc = analyze("O irmão de Marcos chegou. A mãe de Helena saiu.");
    let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["marcos", "helena"]);
}

#[test]
fn english_pack_is_unchanged_by_the_portuguese_pack() {
    let en = extract_candidate_triples("Helena is Marcos's sister.", &Options::default()).unwrap();
    assert!(has(&en, "helena", "sister_of", "marcos"));
    assert!(extract("Helena is Marcos's sister.").is_empty());
}

#[test]
fn bcp47_tags_select_the_reader() {
    for (tag, language) in [
        ("pt", Some(Language::Portuguese)),
        ("pt-BR", Some(Language::Portuguese)),
        ("pt-PT", Some(Language::Portuguese)),
        ("PT_br", Some(Language::Portuguese)),
        ("portuguese", Some(Language::Portuguese)),
        ("es", Some(Language::Spanish)),
        ("en-GB", Some(Language::English)),
        ("tr", None),
        ("p", None),
    ] {
        assert_eq!(Language::from_tag(tag), language, "{tag:?}");
    }
    assert_eq!(Language::Portuguese.tag(), "pt");
}

#[test]
fn portuguese_section_labels_are_headings_not_names() {
    for heading in [
        "Capítulo 3",
        "CAPÍTULO IV",
        "Prólogo",
        "Epílogo",
        "Parte II",
    ] {
        let doc = analyze(&format!(
            "{heading}\n\nHelena abriu a porta. Marcos olhou-a em silêncio.\n\nInês chegou.\n"
        ));
        let ids: Vec<_> = doc.mentions.iter().map(|m| m.id.as_str()).collect();
        assert!(
            !ids.iter().any(|id| id.contains("capítulo")
                || id.contains("prólogo")
                || id.contains("epílogo")
                || id.contains("parte")),
            "{heading}: {ids:?}"
        );
        assert!(ids.contains(&"inês"), "{heading}: {ids:?}");
    }
}

#[test]
fn a_tag_after_a_comma_names_the_speaker_and_ends_the_turn() {
    let text = "— Não quero, disse Helena. Depois saiu.\n— Então vou, respondeu Marcos.\n";
    let doc = analyze(text);
    assert_eq!(
        speakers(text),
        [Some("helena".to_string()), Some("marcos".to_string())]
    );
    assert!(doc.dialogue.lines[0].span[1] < text.find("disse").unwrap());
}

#[test]
fn a_pronoun_tag_names_the_speaker_and_a_vocative_does_not() {
    for text in [
        "A Sra. Ibert entrou.\n\n— Não quero — disse ela.\n",
        "A Sra. Ibert entrou. «Não», disse ela.\n",
    ] {
        assert_eq!(speakers(text), [Some("sra_ibert".to_string())], "{text:?}");
    }
    let text = "O Sr. Duarte entrou.\n\n— Não quero, Helena, disse ele.\n";
    assert_eq!(speakers(text), [Some("sr_duarte".to_string())]);
}

#[test]
fn an_enclitic_or_an_article_still_ends_a_comma_tag() {
    let text = "— Não, respondeu-lhe Helena.\n";
    assert_eq!(speakers(text), [Some("helena".to_string())]);
    let text = "— Vem cá, disse o pai.\n";
    let doc = analyze(text);
    assert!(doc.dialogue.lines[0].span[1] < text.find("disse").unwrap());
}

#[test]
fn an_unresolved_pronoun_tag_names_no_one() {
    assert_eq!(speakers("— Não quero — disse ela.\n"), [None]);
}
