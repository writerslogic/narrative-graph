//! The European language packs. All names and sentences are invented.
use narrative_graph::{
    analyze_document, extract_candidate_triples, speech_spans, DocumentAnalysis, Gender, Language,
    MentionKind, Options, TripleCandidate,
};
use Language::{French as Fr, German as De, Italian as It, Portuguese as Pt, Spanish as Es};

type FirstTurn = (
    Language,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
);
type Gendered = (Language, &'static str, &'static [(&'static str, Gender)]);
type Names = &'static [&'static str];
type Headed = (Language, Names, &'static str, Names, Names);

fn opts(language: Language) -> Options {
    Options {
        language,
        ..Options::default()
    }
}

fn extract(language: Language, text: &str) -> Vec<TripleCandidate> {
    extract_candidate_triples(text, &opts(language)).expect("extraction failed")
}

fn analyze(language: Language, text: &str) -> DocumentAnalysis {
    let doc = analyze_document(text, &opts(language)).expect("analysis failed");
    doc.validate_ranges(text).unwrap();
    doc
}

fn has(c: &[TripleCandidate], s: &str, r: &str, o: &str) -> bool {
    c.iter()
        .any(|t| t.subject == s && t.relation == r && t.object == o)
}

fn speakers(language: Language, text: &str) -> Vec<Option<String>> {
    analyze(language, text)
        .dialogue
        .lines
        .iter()
        .map(|line| line.speaker.clone())
        .collect()
}

fn mention_ids(language: Language, text: &str) -> Vec<String> {
    analyze(language, text)
        .mentions
        .into_iter()
        .map(|m| m.id)
        .collect()
}

#[test]
#[rustfmt::skip]
fn kinship_nouns_yield_their_relation() {
    for (language, text, s, r, o) in [
        (Es, "Elena es la hermana de Marco.", "elena", "sister_of", "marco"),
        (Es, "Bruno es el padre de Lucía.", "bruno", "father_of", "lucía"),
        (Es, "Rosa es la madre de Tomás.", "rosa", "mother_of", "tomás"),
        (Es, "Rosa es la abuela de Tomás.", "rosa", "grandmother_of", "tomás"),
        (Es, "Iván era el tío de Marco.", "iván", "uncle_of", "marco"),
        (Es, "Pía es la prima de Elena.", "elena", "cousin_of", "pía"),
        (Es, "Marta es la esposa de Bruno.", "marta", "wife_of", "bruno"),
        (Es, "Bruno es el hijo de Rosa.", "bruno", "son_of", "rosa"),
        (Es, "Elena, la hermana de Marco, llegó tarde.", "elena", "sister_of", "marco"),
        (Pt, "Helena é a irmã de Marcos.", "helena", "sister_of", "marcos"),
        (Pt, "Bruno é o pai de Lúcia.", "bruno", "father_of", "lúcia"),
        (Pt, "Rosa é a mãe de Tomás.", "rosa", "mother_of", "tomás"),
        (Pt, "Rosa é a avó de Tomás.", "rosa", "grandmother_of", "tomás"),
        (Pt, "Ivo era o tio de Marcos.", "ivo", "uncle_of", "marcos"),
        (Pt, "Pia é a prima de Helena.", "helena", "cousin_of", "pia"),
        (Pt, "Marta é a esposa de Bruno.", "marta", "wife_of", "bruno"),
        (Pt, "Bruno é o filho de Rosa.", "bruno", "son_of", "rosa"),
        (Pt, "Helena, a irmã de Marcos, chegou tarde.", "helena", "sister_of", "marcos"),
        (It, "Elena è la sorella di Marco.", "elena", "sister_of", "marco"),
        (It, "Bruno è il padre di Lucia.", "bruno", "father_of", "lucia"),
        (It, "Rosa è la madre di Tommaso.", "rosa", "mother_of", "tommaso"),
        (It, "Rosa è la nonna di Tommaso.", "rosa", "grandmother_of", "tommaso"),
        (It, "Ivo era lo zio di Marco.", "ivo", "uncle_of", "marco"),
        (It, "Marta è la moglie di Bruno.", "marta", "wife_of", "bruno"),
        (It, "Bruno è il figlio di Rosa.", "bruno", "son_of", "rosa"),
        (It, "Bruno è il marito di Marta.", "bruno", "husband_of", "marta"),
        (It, "Elena, la sorella di Marco, arrivò tardi.", "elena", "sister_of", "marco"),
        (De, "Anna ist die Schwester von Max.", "anna", "sister_of", "max"),
        (De, "Bruno ist der Vater von Lena.", "bruno", "father_of", "lena"),
        (De, "Rosa ist die Mutter von Tom.", "rosa", "mother_of", "tom"),
        (De, "Rosa ist die Großmutter von Tom.", "rosa", "grandmother_of", "tom"),
        (De, "Bruno war der Großvater von Lena.", "bruno", "grandfather_of", "lena"),
        (De, "Ulf war der Onkel von Max.", "ulf", "uncle_of", "max"),
        (De, "Marta ist die Ehefrau von Bruno.", "marta", "wife_of", "bruno"),
        (De, "Bruno ist der Sohn von Rosa.", "bruno", "son_of", "rosa"),
        (De, "Lena ist die Tochter von Rosa.", "lena", "daughter_of", "rosa"),
        (De, "Max, der Bruder von Anna, kam spät.", "max", "brother_of", "anna"),
        (De, "Anna, die Schwester von Max, kam spät.", "anna", "sister_of", "max"),
        (Fr, "Élodie est la sœur de Marc.", "élodie", "sister_of", "marc"),
        (Fr, "Bruno est le père de Lucie.", "bruno", "father_of", "lucie"),
        (Fr, "Rose est la mère de Tom.", "rose", "mother_of", "tom"),
        (Fr, "Rose est la grand-mère de Tom.", "rose", "grandmother_of", "tom"),
        (Fr, "Yves était l'oncle de Marc.", "yves", "uncle_of", "marc"),
        (Fr, "Pia est la cousine d'Élodie.", "pia", "cousin_of", "élodie"),
        (Fr, "Marthe est la femme de Bruno.", "marthe", "wife_of", "bruno"),
        (Fr, "Bruno est le fils de Rose.", "bruno", "son_of", "rose"),
        (Fr, "Bruno est le frère du Dr Marc.", "bruno", "brother_of", "dr_marc"),
        (Fr, "Élodie, la sœur de Marc, arriva tard.", "élodie", "sister_of", "marc"),
    ] {
        let c = extract(language, text);
        assert_eq!(c.len(), 1, "{text:?} yielded {c:?}");
        assert!(has(&c, s, r, o), "{text:?} yielded {c:?}");
    }
}

#[test]
#[rustfmt::skip]
fn genitive_contractions_link_kin_to_a_named_holder() {
    for (text, s, r, o) in [
        ("Rosa é a mãe do Tomás.", "rosa", "mother_of", "tomás"),
        ("Iná é a tia da Helena.", "iná", "aunt_of", "helena"),
        ("Marcos, o irmão da Helena, saiu.", "marcos", "brother_of", "helena"),
    ] {
        assert!(has(&extract(Pt, text), s, r, o), "{text:?}");
    }
}

#[test]
fn a_negated_kinship_claim_is_not_asserted() {
    for (language, text) in [
        (Es, "Elena no es la hermana de Marco."),
        (Pt, "Helena não é a irmã de Marcos."),
        (It, "Elena non è la sorella di Marco."),
        (De, "Anna ist nicht die Schwester von Max."),
        (Fr, "Élodie n'est pas la sœur de Marc."),
        (Fr, "Élodie n’est pas la sœur de Marc."),
    ] {
        assert!(extract(language, text).is_empty(), "{text:?}");
    }
}

#[test]
#[rustfmt::skip]
fn plural_kinship_yields_a_sibling_triple() {
    for (language, text, a, b, or) in [
        (Es, "Elena y Marco son hermanos.", "elena", "marco", ("elena", "brother_of", "marco")),
        (Pt, "Helena e Marcos são irmãos.", "helena", "marcos", ("helena", "brother_of", "marcos")),
        (It, "Elena e Marco sono fratelli.", "elena", "marco", ("elena", "brother_of", "marco")),
        (De, "Anna und Max sind Geschwister.", "anna", "max", ("max", "sibling_of", "anna")),
        (Fr, "Élodie et Marc sont frères.", "élodie", "marc", ("élodie", "brother_of", "marc")),
    ] {
        let c = extract(language, text);
        assert!(has(&c, a, "sibling_of", b) || has(&c, or.0, or.1, or.2), "{text:?} yielded {c:?}");
    }
}

#[test]
#[rustfmt::skip]
fn marriage_phrases_yield_spouses() {
    for (language, text, s, o) in [
        (Es, "Elena se casó con Marco.", "elena", "marco"),
        (Pt, "Helena casou-se com Marcos.", "helena", "marcos"),
        (Pt, "Helena casou com Marcos.", "helena", "marcos"),
        (It, "Elena sposò Marco.", "elena", "marco"),
        (It, "Elena si è sposata con Marco.", "elena", "marco"),
        (It, "Elena è sposata con Marco.", "elena", "marco"),
        (De, "Anna heiratete Max.", "anna", "max"),
        (De, "Anna ist verheiratet mit Max.", "anna", "max"),
        (Fr, "Élodie épousa Marc.", "élodie", "marc"),
        (Fr, "Élodie s'est mariée avec Marc.", "élodie", "marc"),
        (Fr, "Élodie est mariée à Marc.", "élodie", "marc"),
    ] {
        let c = extract(language, text);
        // French may name either spouse first.
        let reversed = language == Fr && has(&c, o, "spouse_of", s);
        assert!(has(&c, s, "spouse_of", o) || reversed, "{text:?} yielded {c:?}");
    }
}

#[test]
#[rustfmt::skip]
fn verb_rules_yield_work_and_mentoring() {
    for (language, text, s, r, o) in [
        (Es, "Marco trabaja en el Archivo.", "marco", "works_at", Some("archivo")),
        (Es, "Marco, quien trabaja en el Archivo, llegó.", "marco", "works_at", Some("archivo")),
        (Es, "Elena mentorea a Marco.", "elena", "mentors", Some("marco")),
        (Pt, "Marcos trabalha no Arquivo.", "marcos", "works_at", Some("arquivo")),
        (Pt, "Marcos trabalha em Arquivo.", "marcos", "works_at", Some("arquivo")),
        (Pt, "Marcos, que trabalha no Arquivo, chegou.", "marcos", "works_at", Some("arquivo")),
        (Pt, "Helena orienta Marcos.", "helena", "mentors", Some("marcos")),
        (It, "Marco lavora per l'Archivio.", "marco", "works_at", None),
        (It, "Marco lavora presso l'Archivio.", "marco", "works_at", None),
        (It, "Marco, che lavora presso l'Archivio, arrivò.", "marco", "works_at", None),
        (It, "Elena fa da mentore a Marco.", "elena", "mentors", Some("marco")),
        (De, "Max arbeitet bei Brandt.", "max", "works_at", Some("brandt")),
        (De, "Max, der bei Brandt arbeitet, kam spät.", "max", "works_at", Some("brandt")),
        (De, "Anna mentort Max.", "anna", "mentors", Some("max")),
        (Fr, "Marc travaille chez Delmas.", "marc", "works_at", Some("delmas")),
        (Fr, "Marc, qui travaille chez Delmas, arriva.", "marc", "works_at", Some("delmas")),
        (Fr, "Élodie mentore Marc.", "élodie", "mentors", Some("marc")),
    ] {
        let c = extract(language, text);
        let found = c
            .iter()
            .any(|t| t.subject == s && t.relation == r && o.map_or(true, |o| t.object == o));
        assert!(found, "{text:?} yielded {c:?}");
    }
}

#[test]
fn english_text_yields_nothing_under_another_pack() {
    let text = "Elena is Marco's sister.";
    let en = extract_candidate_triples(text, &Options::default()).unwrap();
    assert!(has(&en, "elena", "sister_of", "marco"));
    assert!(extract(Es, text).is_empty());
}

#[test]
#[rustfmt::skip]
fn quoted_and_dash_speech_is_attributed_to_the_tagged_speaker() {
    let rows: &[(Language, &str, &[&str])] = &[
        (Es, "«Ven aquí», dijo Marco. «¿Por qué?», preguntó Elena.", &["marco", "elena"]),
        (Es, "“No quiero”, respondió Elena. “Entonces me voy”, gritó Marco.", &["elena", "marco"]),
        (Es, "—¿Por qué? —preguntó Ana.\n\n—Porque sí —respondió Bruno.\n", &["ana", "bruno"]),
        (Pt, "«Vem cá», disse Marcos. «Porquê?», perguntou Helena.", &["marcos", "helena"]),
        (Pt, "“Não quero”, respondeu Helena. “Então vou-me embora”, gritou Marcos.",
            &["helena", "marcos"]),
        (Pt, "— Vou embora — disse Ana.\n— Fica — pediu Bruno.\n", &["ana", "bruno"]),
        (Pt, "— Não quero, disse Helena. Depois saiu.\n— Então vou, respondeu Marcos.\n",
            &["helena", "marcos"]),
        (Pt, "— Não, respondeu-lhe Helena.\n", &["helena"]),
        (It, "«Vieni qui», disse Marco. «Perché?», chiese Elena.", &["marco", "elena"]),
        (It, "“Non voglio”, rispose Elena. “Allora vado”, gridò Marco.", &["elena", "marco"]),
        (It, "— Vieni qui — disse Marco.\n— Perché no — chiese Elena.\n\
              — Perché sì — aggiunse Marco — e basta.\n", &["marco", "elena", "marco"]),
        (It, "— Perché? — chiese Elena.\n\n— Perché sì — rispose Marco.\n", &["elena", "marco"]),
        (It, "— Non voglio, disse Elena. Poi uscì.\n— Allora vado, rispose Marco.\n",
            &["elena", "marco"]),
        (De, "„Komm her“, sagte Max. „Warum?“, fragte Anna.", &["max", "anna"]),
        (De, "»Komm her«, sagte Max. »Warum?«, fragte Anna.", &["max", "anna"]),
        (De, "Anna sagte: „Komm mit.“\n\nLukas fragte: „Wohin?“", &["anna", "lukas"]),
        (De, "„Er sagte ‚Nie wieder‘ und ging“, flüsterte Lukas.", &["lukas"]),
        (Fr, "«Viens ici», dit Marc. «Pourquoi ?», demanda Élodie.", &["marc", "élodie"]),
        (Fr, "«\u{202F}Viens ici\u{202F}», dit Marc. «\u{00A0}Pourquoi\u{00A0}?\u{00A0}», demanda Élodie.",
            &["marc", "élodie"]),
        (Fr, "“Je ne veux pas”, répondit Élodie. “Alors je pars”, cria Marc.", &["élodie", "marc"]),
        (Fr, "— Viens ici, dit Marc.\n\n— Pourquoi ? demanda Élodie.\n", &["marc", "élodie"]),
        // Inverted tags.
        (Fr, "« Viens », répondit Élodie. « Non », dit Marc.", &["élodie", "marc"]),
        (Fr, "M. Duval entra. « Bonjour », dit-il.", &["m_duval"]),
        (Fr, "M. Duval entra. « Bonjour », s'écria-t-il.", &["m_duval"]),
        (Fr, "M. Duval entra. « Bonjour », dit M. Duval.", &["m_duval"]),
        (Fr, "Mme Ibert sourit. « Viens », s'écria-t-elle.", &["mme_ibert"]),
        // An incise inside the guillemets.
        (Fr, "« Oui, dit Marc, je viens. »", &["marc"]),
        (Fr, "Mme Ibert sourit. « Oui, dit-elle, je viens. »", &["mme_ibert"]),
        (Fr, "« Oui, dit Marc, je viens. » « Non, répondit Élodie, reste. »", &["marc", "élodie"]),
    ];
    for &(language, text, names) in rows {
        let want: Vec<_> = names.iter().map(|n| Some(n.to_string())).collect();
        assert_eq!(speakers(language, text), want, "{text:?}");
    }
}

#[test]
fn consecutive_french_dash_lines_are_separate_turns() {
    let text = "— Viens ici, dit Marc.\n— Pourquoi ? demanda Élodie.\n— Parce que.\n";
    let found = speakers(Fr, text);
    assert!(found.len() >= 2, "{found:?}");
    assert_eq!(found[0].as_deref(), Some("marc"));
    assert_eq!(found[1].as_deref(), Some("élodie"));
}

#[test]
#[rustfmt::skip]
fn a_pronoun_tag_names_the_speaker_from_the_narration() {
    let rows: &[(Language, &str, Option<&str>)] = &[
        (Es, "La Sra. Ibáñez entró.\n\n—No quiero —dijo ella.\n", Some("sra_ibáñez")),
        (Pt, "A Sra. Ibert entrou.\n\n— Não quero — disse ela.\n", Some("sra_ibert")),
        (Pt, "A Sra. Ibert entrou. «Não», disse ela.\n", Some("sra_ibert")),
        // The vocative is not the speaker.
        (Pt, "O Sr. Duarte entrou.\n\n— Não quero, Helena, disse ele.\n", Some("sr_duarte")),
        (Pt, "— Não quero — disse ela.\n", None),
        (It, "La Sig.ra Riva entrò.\n\n— No — disse lei.\n", Some("sig.ra_riva")),
        (De, "Frau Weber kam herein. \u{bb}Nein\u{ab}, sagte sie.\n", Some("frau_weber")),
        (De, "Frau Weber kam herein.\n\n\u{bb}Nein\u{ab}, sagte sie.\n", Some("frau_weber")),
    ];
    for &(language, text, name) in rows {
        assert_eq!(speakers(language, text), [name.map(str::to_string)], "{text:?}");
    }
}

#[test]
#[rustfmt::skip]
fn the_first_turn_ends_where_the_narration_resumes() {
    // (text, first speaker if checked, text the turn reaches past, text it stops before)
    let rows: &[FirstTurn] = &[
        (Pt, "— Não quero, disse Helena. Depois saiu.\n— Então vou, respondeu Marcos.\n",
            None, None, Some("disse")),
        (Pt, "— Vem cá, disse o pai.\n", None, None, Some("disse")),
        (It, "— Non voglio, disse Elena. Poi uscì.\n— Allora vado, rispose Marco.\n",
            None, None, Some("disse")),
        (It, "— Lo so, disse che veniva — rispose Marco.\n", Some("marco"), Some("veniva"), None),
        // French goes back to speech after “dit Marc.” without a new dash; other dash languages
        // do not.
        (Fr, "— Bon, dit Marc. On y va ?\n\nIl partit.\n",
            Some("marc"), Some("On y va"), Some("partit")),
    ];
    for &(language, text, speaker, past, before) in rows {
        let doc = analyze(language, text);
        let line = &doc.dialogue.lines[0];
        if let Some(speaker) = speaker {
            assert_eq!(line.speaker.as_deref(), Some(speaker), "{text:?}");
        }
        if let Some(past) = past {
            assert!(line.span[1] > text.find(past).unwrap(), "{text:?}: {line:?}");
        }
        if let Some(before) = before {
            assert!(line.span[1] < text.find(before).unwrap(), "{text:?}: {line:?}");
        }
    }
}

#[test]
#[rustfmt::skip]
fn a_dash_turn_resumes_after_its_tag_and_ends_at_the_paragraph() {
    // (text, end of the first turn, narration between the turns, spoken spans in the first turn)
    let rows: &[(Language, &str, &str, &str, Option<usize>)] = &[
        (Es, "—Me voy —dijo Ana—. No vuelvo.\n\nBruno calló.\n\n—Quédate —respondió Bruno.\n",
            "vuelvo", "calló", None),
        (Pt, "— Vou embora — disse Ana — e não volto. Adeus.\n\nBruno ficou calado.\n\n\
              — Espera — pediu Bruno.\n",
            "Adeus", "calado", Some(2)),
    ];
    for &(language, text, last, narration, spans) in rows {
        let doc = analyze(language, text);
        let lines = &doc.dialogue.lines;
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert_eq!(lines[0].speaker.as_deref(), Some("ana"), "{text:?}");
        if let Some(spans) = spans {
            assert_eq!(lines[0].spoken_spans.len(), spans, "{lines:?}");
        }
        assert!(lines[0].span[1] > text.find(last).unwrap(), "{lines:?}");
        assert!(lines[1].span[0] > text.find(narration).unwrap(), "{lines:?}");
        assert_eq!(lines[1].speaker.as_deref(), Some("bruno"), "{text:?}");
    }
}

#[test]
#[rustfmt::skip]
fn speech_spans_cover_only_what_is_said() {
    let rows: &[(Language, &str, &[&str])] = &[
        // A turn opens after a colon inside a sentence.
        (Es, "Mirando al pueblo, decía:\n—No volveré más. Ya acabó todo para mí.\nPensó de este modo: —A mí me pasa algo.",
            &["—No volveré más.", "Ya acabó todo para mí.", "—A mí me pasa algo."]),
        // A dash that ends a paragraph closes the speech.
        (It, "Il ragazzo gridava: — Babbo, aiutami! Non voglio morire! —\nPinocchio esitò e disse al ragazzo:\n— Mi daresti quattro soldi?",
            &["— Babbo, aiutami!", "Non voglio morire!", "— Mi daresti quattro soldi?"]),
        (De, "„Komm mit“, sagte Lena. Sie ging. »Wohin?« fragte Jonas leise.",
            &["„Komm mit“", "»Wohin?«"]),
    ];
    for &(language, text, want) in rows {
        let spoken: Vec<&str> = speech_spans(text, &opts(language))
            .unwrap()
            .into_iter()
            .map(|[from, to]| &text[from..to])
            .collect();
        assert_eq!(spoken, want, "{text:?}");
    }
}

#[test]
#[rustfmt::skip]
fn honorific_names_are_one_character_with_gender() {
    use Gender::{Feminine as F, Masculine as M};
    let rows: &[Gendered] = &[
        (Es, "El Sr. Duarte vio a la Sra. Ibáñez. Doña Inés llegó. Don Mateo salió.",
            &[("sr_duarte", M), ("sra_ibáñez", F), ("doña_inés", F), ("don_mateo", M)]),
        (Pt, "O Sr. Duarte viu a Sra. Ibáñez. Dona Inês chegou. Dom Mateus saiu.",
            &[("sr_duarte", M), ("sra_ibáñez", F), ("dona_inês", F), ("dom_mateus", M)]),
        (It, "Il Sig. Duarte vide la Sig.ra Ibanez. Donna Ines arrivò. Don Matteo uscì. \
              La Dott.ssa Riva sorrise. Il Dott. Serra tacque.",
            &[("sig_duarte", M), ("sig.ra_ibanez", F), ("donna_ines", F), ("don_matteo", M),
                ("dott.ssa_riva", F), ("dott_serra", M)]),
        (De, "Herr Duarte sah Frau Ibsen. Fräulein Inge kam. Doktor Brandt ging.",
            &[("herr_duarte", M), ("frau_ibsen", F), ("fräulein_inge", F)]),
        (Fr, "M. Duval vit Mme Ibert. Mlle Rey arriva. Docteur Mathis partit.",
            &[("m_duval", M), ("mme_ibert", F), ("mlle_rey", F), ("docteur_mathis", M)]),
    ];
    for &(language, text, expected) in rows {
        let doc = analyze(language, text);
        for &(id, value) in expected {
            let character = doc
                .characters
                .iter()
                .find(|c| c.id == id)
                .unwrap_or_else(|| panic!("{id} missing"));
            assert_eq!(character.gender, Some(value), "{id}");
        }
    }
}

#[test]
#[rustfmt::skip]
fn a_subject_pronoun_resolves_by_gender() {
    for (language, text, id) in [
        (Es, "El Sr. Duarte vio a la Sra. Ibáñez. Ella sonrió.", "sra_ibáñez"),
        (Es, "La Sra. Ibáñez vio al Sr. Duarte. Él sonrió.", "sr_duarte"),
        (Pt, "O Sr. Duarte viu a Sra. Ibáñez. Ela sorriu.", "sra_ibáñez"),
        (Pt, "A Sra. Ibáñez viu o Sr. Duarte. Ele sorriu.", "sr_duarte"),
        (It, "Il Sig. Duarte vide la Signora Ibanez. Lei sorrise.", "signora_ibanez"),
        (It, "La Signora Ibanez vide il Sig. Duarte. Lui sorrise.", "sig_duarte"),
        (De, "Herr Duarte sah Frau Ibsen. Sie lächelte.", "frau_ibsen"),
        (De, "Frau Ibsen sah Herr Duarte. Er lächelte.", "herr_duarte"),
        (Fr, "M. Duval vit Mme Ibert. Elle sourit.", "mme_ibert"),
        (Fr, "Mme Ibert vit M. Duval. Il sourit.", "m_duval"),
    ] {
        let pronouns: Vec<_> = analyze(language, text)
            .mentions
            .into_iter()
            .filter(|m| m.kind == MentionKind::Pronoun)
            .map(|m| m.id)
            .collect();
        assert_eq!(pronouns, [id], "{text:?}");
    }
}

#[test]
#[rustfmt::skip]
fn a_sentence_initial_article_is_not_a_name() {
    for (language, text, ids) in [
        (Es, "El hermano de Marco llegó. La madre de Elena salió.", ["marco", "elena"]),
        (Pt, "O irmão de Marcos chegou. A mãe de Helena saiu.", ["marcos", "helena"]),
        (It, "Il fratello di Marco arrivò. La madre di Elena uscì.", ["marco", "elena"]),
        (Fr, "Le frère de Marc arriva. La mère d'Élodie sortit.", ["marc", "élodie"]),
    ] {
        assert_eq!(mention_ids(language, text), ids, "{text:?}");
    }
}

#[test]
#[rustfmt::skip]
fn section_labels_are_headings_not_names() {
    // (headings, the text under each, parts no id may contain, ids that must be there)
    let rows: &[Headed] = &[
        (Es, &["CAPÍTULO 1"],
            "Elena abrió la puerta. Marco la miró en silencio.\n\nPrólogo\n\nInés llegó.\n",
            &["prólogo", "capítulo"], &["inés"]),
        (Pt, &["Capítulo 3", "Prólogo", "Epílogo", "Parte II"],
            "Helena abriu a porta. Marcos olhou-a em silêncio.\n\nInês chegou.\n",
            &["capítulo", "prólogo", "epílogo", "parte"], &["inês"]),
        (It, &["Capitolo 3", "CAPITOLO IV", "Prologo", "Epilogo", "Parte 2"],
            "Elena aprì la porta. Marco la guardò in silenzio.\n\nIvo arrivò.\n",
            &["capitolo", "prologo", "epilogo", "parte"], &["ivo"]),
        (Fr, &["Chapitre 3"],
            "Élodie ouvrit la porte. Marc la regarda en silence.\n\n\
             CHAPITRE IV\n\nInès arriva.\n\nÉpilogue\n\nLéa partit.\n\nPrologue\n\nNoé dormit.\n",
            &["prologue", "chapitre", "iv"], &["inès", "noé"]),
    ];
    for &(language, headings, body, forbidden, present) in rows {
        for heading in headings {
            let ids = mention_ids(language, &format!("{heading}\n\n{body}"));
            assert!(
                !ids.iter().any(|id| forbidden.iter().any(|w| id.contains(w))),
                "{heading:?}: {ids:?}"
            );
            for name in present {
                assert!(ids.iter().any(|id| id == name), "{heading:?}: {ids:?}");
            }
        }
    }
}

#[test]
fn german_headings_leave_only_the_two_names() {
    for heading in [
        "Kapitel 3",
        "Erstes Kapitel",
        "Prolog",
        "Epilog",
        "Vorwort",
        "Anhang",
        "Teil 2",
    ] {
        let text = format!("{heading}\n\nAnna öffnete die Tür. Lukas sah sie an.\n\n");
        let ids = mention_ids(De, &text);
        assert!(
            ids.iter().all(|id| id == "anna" || id == "lukas"),
            "{heading:?}: {ids:?}"
        );
        assert!(ids.contains(&"anna".to_string()), "{heading:?}: {ids:?}");
    }
}

#[test]
fn german_common_nouns_are_not_characters_but_names_are() {
    let text = "Anna öffnete die Tür und trat in das Haus. Im Flur stand ein alter Mann mit \
                dem Hut in der Hand. „Guten Abend“, sagte Anna. „Ist Lukas schon da?“\n\n\
                Die Frau des Wirtes brachte Wasser und Brot. Am Abend kam Lukas mit seiner \
                Mutter zum Bahnhof. Der Kutscher, der Bäcker und die alte Frau warteten vor \
                dem Haus. Annas Bruder Lukas schwieg.";
    let ids = mention_ids(De, text);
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
#[rustfmt::skip]
fn a_german_name_ending_in_s_is_not_cut_to_a_stem() {
    let rows: &[(&str, &[&str], &[&str])] = &[
        // Before a noun, the final s stays unless the text names the person without it.
        ("Thomas Mann las die Zeitung. Thomas lachte.", &["thomas"], &["thoma"]),
        // Outside the genitive, the name stays apart from its stem.
        ("Andreas und Andrea gingen. Andreas lachte. Andrea weinte.", &["andreas", "andrea"], &[]),
    ];
    for &(text, present, absent) in rows {
        let ids = mention_ids(De, text);
        for name in present {
            assert!(ids.iter().any(|id| id == name), "{name} missing: {ids:?}");
        }
        for name in absent {
            assert!(!ids.iter().any(|id| id == name), "{name} present: {ids:?}");
        }
    }
}

#[test]
#[rustfmt::skip]
fn bcp47_tags_select_the_reader() {
    for (tag, language) in [
        ("es", Some(Es)),
        ("es-419", Some(Es)),
        ("ES_mx", Some(Es)),
        ("spanish", Some(Es)),
        ("pt", Some(Pt)),
        ("portuguese", Some(Pt)),
        ("it", Some(It)),
        ("italian", Some(It)),
        ("de", Some(De)),
        ("german", Some(De)),
        ("fr", Some(Fr)),
        ("french", Some(Fr)),
        ("zh-Hant-TW", Some(Language::Chinese)),
        ("en-GB", Some(Language::English)),
        ("tr", None),
        ("", None),
        ("e", None),
    ] {
        assert_eq!(Language::from_tag(tag), language, "{tag:?}");
    }
    for (language, tag) in [(Es, "es"), (Pt, "pt"), (It, "it"), (De, "de"), (Fr, "fr")] {
        assert_eq!(language.tag(), tag);
    }
}

#[test]
fn two_hyphens_open_a_raya_turn_and_its_tag() {
    let text = "Ana salió.\n\n--Espera --dijo Luis--. No te vayas.\n";
    let doc = analyze(Es, text);
    let lines = &doc.dialogue.lines;
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].speaker.as_deref(), Some("luis"));
    assert_eq!(lines[0].spoken_spans.len(), 2, "{lines:?}");
    let spoken: Vec<&str> = lines[0]
        .spoken_spans
        .iter()
        .map(|&[from, to]| &text[from..to])
        .collect();
    assert!(spoken[0].contains("Espera"), "{spoken:?}");
    assert!(spoken[1].contains("No te vayas"), "{spoken:?}");
}

#[test]
fn two_hyphens_as_a_narration_pause_open_no_turn() {
    let text = "Ana salió --sin mirar atrás-- y cerró la puerta.\n";
    assert!(analyze(Es, text).dialogue.lines.is_empty());
}

#[test]
fn two_hyphens_touching_the_verb_keep_the_speaker() {
    let text = "--Vou embora --disse Ana--.\n";
    assert_eq!(speakers(Pt, text), [Some("ana".to_string())]);
}

#[test]
fn a_line_of_only_hyphens_is_a_scene_break() {
    let text = "--Espera --dijo Luis.\n\n-----\n\nLuis durmió toda la noche.\n";
    assert_eq!(speakers(Es, text), [Some("luis".to_string())]);
}

#[test]
fn a_pause_on_a_wrapped_line_opens_no_dash_dialogue() {
    let text = "«Espera», dijo Luis\n--sin mirarla-- y salió.\n\n«No», respondió Ana.\n";
    assert_eq!(
        speakers(Es, text),
        [Some("luis".to_string()), Some("ana".to_string())]
    );
}

#[test]
fn two_hyphens_open_a_french_dash_turn() {
    let text = "-- Viens ici, dit Marc.\n\n-- Pourquoi ? demanda Élodie.\n";
    assert_eq!(
        speakers(Fr, text),
        [Some("marc".to_string()), Some("élodie".to_string())]
    );
}

#[test]
fn two_hyphens_open_an_italian_dash_turn_and_its_tag() {
    let text = "-- Vieni qui -- disse Marco -- e resta.\n-- Perché no -- chiese Elena.\n";
    assert_eq!(
        speakers(It, text),
        [Some("marco".to_string()), Some("elena".to_string())]
    );
}

#[test]
fn two_hyphens_open_a_travessao_turn_and_its_tag() {
    let text = "-- Vou embora -- disse Ana -- e não volto.\n-- Fica -- pediu Bruno.\n";
    assert_eq!(
        speakers(Pt, text),
        [Some("ana".to_string()), Some("bruno".to_string())]
    );
}

#[test]
#[rustfmt::skip]
fn two_hyphens_open_and_close_where_a_dash_does() {
    let rows: &[(Language, &str, &[&str])] = &[
        // The dash that closes a turn is not a scene break.
        (It, "-- Babbo, aiutami! --\n\nPinocchio esitò.\n", &["-- Babbo, aiutami!"]),
        // After a colon, on the next line or inside a wrapped one.
        (Es, "Ana calló.\n\nLuis dijo:\n--No voy.\n", &["--No voy."]),
        (Es, "Ana calló.\n\nLuis se levantó\ny dijo: --No voy.\n", &["--No voy."]),
        // No blank lines: a turn follows a finished line, a pause does not.
        (Es, "Ana salió.\n--Espera --dijo Luis.\n", &["--Espera --"]),
        (Es, "Ana salió\n--sin mirar atrás-- y cerró la puerta.\n", &[]),
        (Es, "«Espera», dijo Luis\n--sin mirarla-- y salió.\n", &["«Espera»"]),
    ];
    for &(language, text, want) in rows {
        let spoken: Vec<&str> = speech_spans(text, &opts(language))
            .unwrap()
            .into_iter()
            .map(|[from, to]| &text[from..to])
            .collect();
        assert_eq!(spoken, want, "{text:?}");
    }
}
