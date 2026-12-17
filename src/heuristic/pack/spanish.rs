//! Spanish vocabulary and relation rules.
//!
//! Spanish has no possessive clitic or infinitive marker and negates with a separate word, so those
//! fields hold `NONE`, which cannot occur in prose. Relations come from the genitive “de” and from
//! phrase and verb rules. Only the document reader's original proposals are used (see `collect_candidates`).

use super::super::relations::cooccurrence::base;
use super::phrases::rule;
use super::{LanguagePack, PhraseRule, Slot, VerbRule};

/// A marker that never matches text, for English constructs Spanish lacks.
const NONE: &str = "\0";

pub static SPANISH: LanguagePack = LanguagePack {
    sentence_openers: SENTENCE_OPENERS,
    function_words: &[],
    name_particles: &[
        "de", "del", "la", "las", "los", "van", "von", "da", "dos", "das",
    ],
    honorifics: HONORIFICS,
    honorific_qualifiers: &[],
    pronouns: &["él", "ella", "ellos", "ellas"],
    masculine_pronouns: &["él"],
    feminine_pronouns: &["ella"],
    neuter_pronouns: &[],
    plural_pronouns: &["ellos", "ellas"],
    masculine_titles: &["sr", "señor", "don", "dr"],
    feminine_titles: &["sra", "srta", "señora", "señorita", "doña", "dra"],
    determiners: &["el", "la", "los", "las", "un", "una", "unos", "unas"],
    deictic_pronouns: &[
        "yo", "me", "mi", "mis", "mío", "mía", "tú", "te", "ti", "tu", "tus", "usted", "ustedes",
        "nosotros", "nosotras", "nos", "nuestro", "nuestra",
    ],
    speech_verbs: SPEECH_VERBS,
    resuming_verbs: &["continuó", "prosiguió", "siguió", "añadió"],
    subject_pronouns: &["él", "ella", "ellos", "ellas"],
    clause_openers: &[
        "y", "e", "o", "pero", "porque", "cuando", "aunque", "si", "que", "donde", "mientras",
        "como", "después", "antes", "entonces", "sino", "pues", "hasta", "desde",
    ],
    locative_prepositions: &[
        "en", "cerca", "dentro", "fuera", "sobre", "tras", "hacia", "desde",
    ],
    temporal_names: &[
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
        "domingo",
        "navidad",
        "pascua",
    ],
    abbreviations: &[
        "sr", "sra", "srta", "dr", "dra", "ud", "uds", "etc", "av", "avda", "pág", "pp", "cía",
        "gral", "cap", "tte", "col", "prof", "lic", "ing",
    ],
    ambiguous_abbreviations: &["no", "núm", "vol", "ed", "fig"],
    possessive_nouns: POSSESSIVE_NOUNS,
    possessive_copulas: &["es", "era", "fue"],
    appositive_modifiers: &[
        "el", "la", "un", "una", "este", "esta", "ese", "esa", "su", "mi", "nuestra", "nuestro",
        "joven", "querida", "querido", "pobre", "difunta", "difunto", "mayor", "menor", "única",
        "único", "mejor", "gemela", "gemelo", "adoptiva", "adoptivo", "nueva", "nuevo",
    ],
    suspending_words: &["si", "quizá", "quizás", "podría", "pudiera", "debería"],
    negators: &["no", "nunca", "jamás", "ni", "tampoco"],
    single_filler_relations: &["mother_of", "father_of"],
    negation_clitic: NONE,
    infinitive_marker: "",
    possessive_clitic: NONE,
    genitive_link: "de",
    phrase_conjunction: " y ",
    relative_opener: ", quien ",
    verb_rules: VERB_RULES,
    relative_rules: RELATIVE_RULES,
    phrase_rules: PHRASE_RULES,
    phrase_fillers: &[
        "había",
        "ha",
        "han",
        "fue",
        "era",
        "es",
        "son",
        "eran",
        "fueron",
        "también",
        "todavía",
        "ya",
        "pronto",
        "luego",
        "finalmente",
        "siempre",
        "solo",
        "nunca",
        "no",
        "se",
        "después",
        "rápidamente",
        "recientemente",
        "antes",
        "originalmente",
    ],
    phrase_trailers: &["el", "la", "los", "las", "un", "una", "su", "sus"],
    place_heads: &[
        "calle",
        "avenida",
        "plaza",
        "puente",
        "parque",
        "jardín",
        "jardines",
        "lago",
        "río",
        "bahía",
        "playa",
        "isla",
        "islas",
        "monte",
        "montaña",
        "montañas",
        "colina",
        "valle",
        "bosque",
        "selva",
        "desierto",
        "cañón",
        "puerto",
        "pueblo",
        "ciudad",
        "villa",
        "aldea",
        "barrio",
        "provincia",
        "reino",
        "condado",
        "estación",
        "iglesia",
        "catedral",
        "castillo",
        "palacio",
        "mercado",
        "hotel",
        "hospital",
        "biblioteca",
        "museo",
        "teatro",
        "finca",
    ],
    org_heads: &[
        "compañía",
        "empresa",
        "corporación",
        "banco",
        "fundación",
        "universidad",
        "colegio",
        "instituto",
        "ministerio",
        "ayuntamiento",
        "gobierno",
        "policía",
        "ejército",
        "sociedad",
        "asociación",
        "club",
        "sindicato",
        "editorial",
        "periódico",
        "archivo",
    ],
    place_leads: &[
        "monte", "puerto", "cabo", "fuerte", "san", "santa", "isla", "lago", "ciudad",
    ],
    place_names: &[
        "españa",
        "méxico",
        "argentina",
        "chile",
        "colombia",
        "perú",
        "cuba",
        "venezuela",
        "ecuador",
        "uruguay",
        "paraguay",
        "bolivia",
        "madrid",
        "barcelona",
        "sevilla",
        "valencia",
        "lima",
        "bogotá",
        "santiago",
        "caracas",
        "quito",
        "francia",
        "italia",
        "alemania",
        "portugal",
        "europa",
        "américa",
        "áfrica",
        "asia",
    ],
    thing_names: &[
        "español",
        "inglés",
        "francés",
        "alemán",
        "italiano",
        "portugués",
        "latín",
        "castellano",
    ],
    possessive_pronouns: &["su", "sus", "mi", "mis", "nuestro", "nuestra"],
    first_person_pronouns: &["yo", "me", "mi", "mis", "mío", "mía", "nuestro", "nuestra"],
    plural_nouns: PLURAL_NOUNS,
    plural_copulas: &["son", "eran", "fueron"],
    plural_modifiers: &[
        "muy",
        "grandes",
        "verdaderos",
        "verdaderas",
        "íntimos",
        "íntimas",
    ],
    object_followers: &[
        "en", "con", "para", "por", "de", "desde", "y", "pero", "como", "cuando", "después",
        "antes", "mientras", "otra", "ayer", "hoy", "allí", "aquí", "también", "porque", "hasta",
    ],
    possessive_tails: &[
        "para", "desde", "durante", "hasta", "cuando", "mientras", "antes", "después", "en", "con",
        "entonces", "ahora", "allí", "aquí", "también", "otra", "como", "por", "que", "quien",
    ],
    // Polyglossia's gloss-spanish names, with the prologue and epilogue.
    section_words: &[
        "apéndice",
        "capítulo",
        "epílogo",
        "parte",
        "prefacio",
        "prólogo",
    ],
    genitive_contractions: &[],
    dash_dialogue: true,
    common_nouns: &[],
    elisions: &[],
    inverted_tags: false,
};

#[rustfmt::skip]
const SENTENCE_OPENERS: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "y", "o", "pero", "si", "no", "sí",
    "en", "a", "al", "de", "del", "con", "sin", "por", "para", "sobre", "entre", "hasta", "desde",
    "hacia", "tras", "ante", "bajo", "según", "cuando", "mientras", "aunque", "porque", "como",
    "donde", "que", "quién", "qué", "cómo", "dónde", "cuándo", "cuál", "entonces", "luego",
    "después", "antes", "ahora", "aquí", "allí", "ayer", "hoy", "mañana", "anoche", "siempre",
    "nunca", "quizá", "quizás", "tal", "todo", "todos", "toda", "todas", "cada", "otro", "otra",
    "algún", "alguna", "algunos", "ningún", "ninguna", "este", "esta", "estos", "estas", "ese",
    "esa", "esos", "esas", "aquel", "aquella", "su", "sus", "mi", "mis", "tu", "tus", "nuestro",
    "nuestra", "yo", "tú", "usted", "nosotros", "ellos", "ellas", "él", "ella", "ya", "pues",
    "ah", "oh", "ay", "vaya", "bueno", "claro", "gracias", "hola", "adiós", "mira", "oye",
    "había", "hay", "fue", "era", "es", "son", "ser", "estaba", "está", "además",
    "incluso", "también", "tampoco", "apenas", "casi", "solo", "sólo", "muy", "más", "menos",
    "lo", "le", "les", "se", "me", "te", "nos",
];

#[rustfmt::skip]
const HONORIFICS: &[&str] = &[
    "sr", "sra", "srta", "señor", "señora", "señorita", "don", "doña", "dr", "dra", "doctor",
    "doctora", "profesor", "profesora", "capitán", "coronel", "general", "teniente", "sargento",
    "almirante", "obispo", "cardenal", "juez", "jueza",
    "licenciado", "licenciada", "ingeniero", "ingeniera", "alcalde", "alcaldesa", "inspector",
    "comisario", "doncella", "fray", "sor",
];

#[rustfmt::skip]
const SPEECH_VERBS: &[&str] = &[
    "dijo", "dice", "preguntó", "pregunta", "respondió", "responde", "contestó", "contesta",
    "gritó", "grita", "susurró", "susurra", "murmuró", "murmura", "exclamó", "exclama",
    "replicó", "replica", "añadió", "añade", "continuó", "continúa", "prosiguió", "insistió",
    "insiste", "declaró", "declara", "afirmó", "afirma", "explicó", "explica", "comentó",
    "comenta", "observó", "observa", "advirtió", "advierte", "suplicó", "suplica", "ordenó",
    "ordena", "sugirió", "sugiere", "interrumpió", "interrumpe", "balbuceó", "musitó", "sollozó",
    "rugió", "protestó", "protesta", "aseguró", "asegura", "recordó", "recuerda", "repitió",
    "repite", "pidió", "pide", "llamó", "llama", "rió", "bufó", "gruñó", "siguió",
];

const POSSESSIVE_NOUNS: &[(&str, &str, f32)] = &[
    ("hermana", "sister_of", base::POSSESSIVE_FACTUAL),
    ("hermano", "brother_of", base::POSSESSIVE_FACTUAL),
    ("madre", "mother_of", base::POSSESSIVE_FACTUAL),
    ("padre", "father_of", base::POSSESSIVE_FACTUAL),
    ("abuela", "grandmother_of", base::POSSESSIVE_FACTUAL),
    ("abuelo", "grandfather_of", base::POSSESSIVE_FACTUAL),
    ("hija", "daughter_of", base::POSSESSIVE_FACTUAL),
    ("hijo", "son_of", base::POSSESSIVE_FACTUAL),
    ("esposa", "wife_of", base::POSSESSIVE_FACTUAL),
    ("esposo", "husband_of", base::POSSESSIVE_FACTUAL),
    ("mujer", "wife_of", base::POSSESSIVE_FACTUAL),
    ("marido", "husband_of", base::POSSESSIVE_FACTUAL),
    ("prima", "cousin_of", base::POSSESSIVE_FACTUAL),
    ("primo", "cousin_of", base::POSSESSIVE_FACTUAL),
    ("tía", "aunt_of", base::POSSESSIVE_FACTUAL),
    ("tío", "uncle_of", base::POSSESSIVE_FACTUAL),
    ("sobrina", "niece_of", base::POSSESSIVE_FACTUAL),
    ("sobrino", "nephew_of", base::POSSESSIVE_FACTUAL),
    ("viuda", "widow_of", base::POSSESSIVE_FACTUAL),
    ("madrastra", "stepmother_of", base::POSSESSIVE_FACTUAL),
    ("padrastro", "stepfather_of", base::POSSESSIVE_FACTUAL),
    ("hijastra", "stepdaughter_of", base::POSSESSIVE_FACTUAL),
    ("hijastro", "stepson_of", base::POSSESSIVE_FACTUAL),
    ("nieto", "grandson_of", base::POSSESSIVE_FACTUAL),
    ("madrina", "godmother_of", base::POSSESSIVE_FACTUAL),
    ("padrino", "godfather_of", base::POSSESSIVE_FACTUAL),
    ("ahijado", "godson_of", base::POSSESSIVE_FACTUAL),
    ("ahijada", "goddaughter_of", base::POSSESSIVE_FACTUAL),
    ("gemelo", "twin_of", base::POSSESSIVE_FACTUAL),
    ("gemela", "twin_of", base::POSSESSIVE_FACTUAL),
    ("prometida", "fiance_of", base::POSSESSIVE_FACTUAL),
    ("prometido", "fiance_of", base::POSSESSIVE_FACTUAL),
    ("novia", "girlfriend_of", base::POSSESSIVE_FACTUAL),
    ("novio", "boyfriend_of", base::POSSESSIVE_FACTUAL),
    ("suegra", "mother_in_law_of", base::POSSESSIVE_FACTUAL),
    ("suegro", "father_in_law_of", base::POSSESSIVE_FACTUAL),
    ("cuñada", "sister_in_law_of", base::POSSESSIVE_FACTUAL),
    ("cuñado", "brother_in_law_of", base::POSSESSIVE_FACTUAL),
    ("amigo", "friend_of", base::POSSESSIVE_STANCE),
    ("amiga", "friend_of", base::POSSESSIVE_STANCE),
    ("enemigo", "enemy_of", base::POSSESSIVE_STANCE),
    ("enemiga", "enemy_of", base::POSSESSIVE_STANCE),
    ("rival", "rival_of", base::POSSESSIVE_STANCE),
    ("aliado", "ally_of", base::POSSESSIVE_STANCE),
    ("aliada", "ally_of", base::POSSESSIVE_STANCE),
    ("compañero", "companion_of", base::POSSESSIVE_STANCE),
    ("compañera", "companion_of", base::POSSESSIVE_STANCE),
    ("jefe", "boss_of", base::POSSESSIVE_FACTUAL),
    ("jefa", "boss_of", base::POSSESSIVE_FACTUAL),
    ("vecino", "neighbor_of", base::POSSESSIVE_FACTUAL),
    ("vecina", "neighbor_of", base::POSSESSIVE_FACTUAL),
    ("maestro", "teacher_of", base::POSSESSIVE_FACTUAL),
    ("maestra", "teacher_of", base::POSSESSIVE_FACTUAL),
    ("alumno", "student_of", base::POSSESSIVE_FACTUAL),
    ("alumna", "student_of", base::POSSESSIVE_FACTUAL),
    ("aprendiz", "apprentice_of", base::POSSESSIVE_FACTUAL),
    ("tutor", "guardian_of", base::POSSESSIVE_FACTUAL),
    ("tutora", "guardian_of", base::POSSESSIVE_FACTUAL),
    ("abogado", "lawyer_of", base::POSSESSIVE_FACTUAL),
    ("abogada", "lawyer_of", base::POSSESSIVE_FACTUAL),
    ("mentor", "mentors", base::POSSESSIVE_FACTUAL),
    ("mentora", "mentors", base::POSSESSIVE_FACTUAL),
];

const PLURAL_NOUNS: &[(&str, &str, f32)] = &[
    ("hermanas", "sister_of", base::POSSESSIVE_FACTUAL),
    ("hermanos", "brother_of", base::POSSESSIVE_FACTUAL),
    ("primos", "cousin_of", base::POSSESSIVE_FACTUAL),
    ("primas", "cousin_of", base::POSSESSIVE_FACTUAL),
    ("gemelos", "twin_of", base::POSSESSIVE_FACTUAL),
    ("gemelas", "twin_of", base::POSSESSIVE_FACTUAL),
    ("casados", "spouse_of", base::POSSESSIVE_FACTUAL),
    ("casadas", "spouse_of", base::POSSESSIVE_FACTUAL),
    ("amigos", "friend_of", base::POSSESSIVE_STANCE),
    ("amigas", "friend_of", base::POSSESSIVE_STANCE),
    ("enemigos", "enemy_of", base::POSSESSIVE_STANCE),
    ("rivales", "rival_of", base::POSSESSIVE_STANCE),
    ("aliados", "ally_of", base::POSSESSIVE_STANCE),
    ("compañeros", "colleague_of", base::POSSESSIVE_STANCE),
    ("vecinos", "neighbor_of", base::POSSESSIVE_STANCE),
];

const VERB_RULES: &[VerbRule] = &[
    VerbRule {
        marker: " mentorea",
        also: None,
        passive_marker: Some(" por"),
        relation: "mentors",
        rule: "verb-mentor-pattern",
        base: base::VERB,
    },
    VerbRule {
        marker: " trabaja",
        also: Some(" en"),
        passive_marker: None,
        relation: "works_at",
        rule: "verb-works-at-pattern",
        base: base::VERB,
    },
    VerbRule {
        marker: " trabajó",
        also: Some(" en"),
        passive_marker: None,
        relation: "works_at",
        rule: "verb-works-at-pattern",
        base: base::VERB,
    },
];

const RELATIVE_RULES: &[VerbRule] = &[
    VerbRule {
        marker: "trabaja",
        also: Some("en"),
        passive_marker: None,
        relation: "works_at",
        rule: "relative-works-at-pattern",
        base: base::RELATIVE_CLAUSE,
    },
    VerbRule {
        marker: "mentorea",
        also: None,
        passive_marker: None,
        relation: "mentors",
        rule: "relative-mentor-pattern",
        base: base::RELATIVE_CLAUSE,
    },
];

use Slot::Person;

const PHRASE_RULES: &[PhraseRule] = &[
    rule(
        &[
            "casó con",
            "se casó con",
            "casada con",
            "casado con",
            "se casa con",
            "contrajo matrimonio con",
        ],
        "spouse_of",
        "phrase-marry",
        base::PHRASE_FACTUAL,
        Person,
        Person,
    ),
    rule(
        &[
            "se divorció de",
            "divorciada de",
            "divorciado de",
            "se divorcia de",
        ],
        "divorced",
        "phrase-divorce",
        base::PHRASE_FACTUAL,
        Person,
        Person,
    ),
    rule(
        &["comprometida con", "comprometido con", "se comprometió con"],
        "engaged_to",
        "phrase-engaged",
        base::PHRASE_FACTUAL,
        Person,
        Person,
    ),
];

#[cfg(test)]
mod tests {
    use super::SPANISH;

    #[test]
    fn every_resuming_verb_is_a_speech_verb() {
        for verb in SPANISH.resuming_verbs {
            assert!(SPANISH.speech_verbs.contains(verb), "{verb}");
        }
    }

    #[test]
    fn agreement_pronouns_and_titles_are_listed() {
        for p in SPANISH
            .masculine_pronouns
            .iter()
            .chain(SPANISH.feminine_pronouns)
            .chain(SPANISH.plural_pronouns)
        {
            assert!(SPANISH.pronouns.contains(p), "{p}");
        }
        for t in SPANISH
            .masculine_titles
            .iter()
            .chain(SPANISH.feminine_titles)
        {
            assert!(SPANISH.honorifics.contains(t), "{t}");
        }
    }
}
