//! Vocabulary for readers that use capitalization, possessive clitics and sentence-final punctuation.

use super::relations::cooccurrence::base;

mod french;
mod german;
mod italian;
mod names;
mod phrases;
mod portuguese;
mod spanish;

pub use french::FRENCH;
pub use german::GERMAN;
pub use italian::ITALIAN;
pub use portuguese::PORTUGUESE;
pub use spanish::SPANISH;

/// Case-insensitive comparison with a lowercase vocabulary form, covering accented letters.
pub(super) fn eq_ci(word: &str, form: &str) -> bool {
    if form.is_ascii() {
        word.eq_ignore_ascii_case(form)
    } else {
        word.to_lowercase() == form
    }
}

/// A relation licensed by one or two markers between the mentions.
pub struct VerbRule {
    /// A leading space in the marker requires a preceding word boundary.
    pub marker: &'static str,
    /// Optional second marker required in the same window.
    pub also: Option<&'static str>,
    /// A matching marker reverses the subject and object.
    pub passive_marker: Option<&'static str>,
    pub relation: &'static str,
    pub rule: &'static str,
    pub base: f32,
}

/// Required evidence for the corresponding mention in a phrase rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Anything not positively known to be a place, organization or thing.
    Person,
    /// Anything not positively known to be a person.
    Place,
    /// Positively a place or organization by its own words.
    Venue,
    Any,
}

/// Matches the complete phrase between mentions after removing fillers and trailing determiners.
pub struct PhraseRule {
    pub phrases: &'static [&'static str],
    pub relation: &'static str,
    pub rule: &'static str,
    pub base: f32,
    /// The two slots follow source order, including in passive phrases.
    pub subject: Slot,
    pub object: Slot,
    /// The relation's subject is the later mention.
    pub passive: bool,
}

/// Relations whose converse is the same fact, by their names before ontology mapping.
pub fn is_symmetric(relation: &str) -> bool {
    matches!(
        relation,
        "acquaintance_of"
            | "ally_of"
            | "argues_with"
            | "broke_up_with"
            | "classmate_of"
            | "colleague_of"
            | "companion_of"
            | "cousin_of"
            | "coworker_of"
            | "dating"
            | "divorced"
            | "enemy_of"
            | "engaged_to"
            | "ex_of"
            | "fiance_of"
            | "friend_of"
            | "lives_with"
            | "lover_of"
            | "meets"
            | "neighbor_of"
            | "partner_of"
            | "rival_of"
            | "roommate_of"
            | "sibling_of"
            | "spouse_of"
            | "twin_of"
            | "works_with"
    )
}

/// Whether a lowercase word list contains `word` in any capitalization, accented letters included.
pub(super) fn lists(list: &[&str], word: &str) -> bool {
    if !word.is_ascii() {
        return list
            .iter()
            .any(|entry| !entry.is_ascii() && eq_ci(word, entry));
    }
    // Most entries differ in length or first letter, which is cheaper to see than to compare whole.
    let initial = word.bytes().next().unwrap_or(0) | 0x20;
    list.iter().any(|entry| {
        entry.len() == word.len()
            && entry.bytes().next().unwrap_or(0) | 0x20 == initial
            && word.eq_ignore_ascii_case(entry)
    })
}

/// Whether a first-person pronoun speaks for more people than the narrator.
pub(super) fn is_shared_pronoun(word: &str) -> bool {
    among(&["our", "nuestro", "nuestra", "nuestros", "nuestras"], word)
}

/// `lists` for a list written out at the call. Its first letters and lengths fold into one constant,
/// which rules most words out without reading the list. Accented entries need `lists`.
#[inline(always)]
pub(super) fn among<const N: usize>(list: &[&str; N], word: &str) -> bool {
    let bit = |s: &str| {
        let initial = s.as_bytes().first().copied().unwrap_or(0);
        1u128 << ((initial & 31) << 2 | s.len() as u8 & 3)
    };
    let kinds = list.iter().fold(0, |kinds, entry| kinds | bit(entry));
    kinds & bit(word) != 0 && lists(list, word)
}

/// Counting words up to ninety.
pub(super) const CARDINALS: &[&str] = &[
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
];

/// Vocabulary and relation rules for a language.
pub struct LanguagePack {
    pub sentence_openers: &'static [&'static str],
    /// Openers that never begin a name, wherever they are capitalized.
    pub function_words: &'static [&'static str],
    pub name_particles: &'static [&'static str],
    pub honorifics: &'static [&'static str],
    pub honorific_qualifiers: &'static [&'static str],
    pub pronouns: &'static [&'static str],
    /// Every agreement-specific pronoun must also appear in `pronouns`.
    pub masculine_pronouns: &'static [&'static str],
    pub feminine_pronouns: &'static [&'static str],
    pub neuter_pronouns: &'static [&'static str],
    pub plural_pronouns: &'static [&'static str],
    /// Gendered titles must also appear in `honorifics`.
    pub masculine_titles: &'static [&'static str],
    pub feminine_titles: &'static [&'static str],
    pub determiners: &'static [&'static str],
    /// Pronouns whose referent depends on who speaks or listens.
    pub deictic_pronouns: &'static [&'static str],
    pub speech_verbs: &'static [&'static str],
    /// Reporting verbs that continue the preceding speaker's turn.
    pub resuming_verbs: &'static [&'static str],
    /// Only subject pronouns contribute agreement evidence about a preceding name.
    pub subject_pronouns: &'static [&'static str],
    pub clause_openers: &'static [&'static str],
    /// Prepositions whose object supplies positive evidence of a place.
    pub locative_prepositions: &'static [&'static str],
    pub temporal_names: &'static [&'static str],
    pub abbreviations: &'static [&'static str],
    /// Abbreviations that double as ordinary words or names; they abbreviate only before a lowercase word or digit.
    pub ambiguous_abbreviations: &'static [&'static str],
    pub possessive_nouns: &'static [(&'static str, &'static str, f32)],
    pub possessive_copulas: &'static [&'static str],
    pub appositive_modifiers: &'static [&'static str],
    pub suspending_words: &'static [&'static str],
    pub negators: &'static [&'static str],
    /// Relations that admit one subject per object.
    pub single_filler_relations: &'static [&'static str],
    pub negation_clitic: &'static str,
    pub infinitive_marker: &'static str,
    pub possessive_clitic: &'static str,
    pub genitive_link: &'static str,
    pub phrase_conjunction: &'static str,
    pub relative_opener: &'static str,
    pub verb_rules: &'static [VerbRule],
    pub relative_rules: &'static [VerbRule],
    pub phrase_rules: &'static [PhraseRule],
    /// Prefixes stripped before matching the complete phrase between two mentions.
    pub phrase_fillers: &'static [&'static str],
    /// Suffixes stripped before matching the complete phrase.
    pub phrase_trailers: &'static [&'static str],
    pub place_heads: &'static [&'static str],
    pub org_heads: &'static [&'static str],
    pub place_leads: &'static [&'static str],
    pub place_names: &'static [&'static str],
    pub thing_names: &'static [&'static str],
    pub possessive_pronouns: &'static [&'static str],
    /// First-person forms require a caller-supplied narrator.
    pub first_person_pronouns: &'static [&'static str],
    /// Tuples of plural noun, relation and base confidence.
    pub plural_nouns: &'static [(&'static str, &'static str, f32)],
    pub plural_copulas: &'static [&'static str],
    pub plural_modifiers: &'static [&'static str],
    /// Words that can close a phrase after an object pronoun.
    pub object_followers: &'static [&'static str],
    /// Words that can follow a possessed relational noun without making it a modifier.
    pub possessive_tails: &'static [&'static str],
    /// Words besides the English ones that name a division of a book, as in “Capítulo 3”.
    pub section_words: &'static [&'static str],
    /// Contractions of `genitive_link` with an article, as in Portuguese “do” and French “du”.
    pub genitive_contractions: &'static [&'static str],
    /// A paragraph opening with a dash is a speaker turn whose tag sits between two dashes.
    pub dash_dialogue: bool,
    /// Lowercase nouns for a language that capitalizes every noun, as German does. A capitalized
    /// word that is one of these, or follows a determiner, is not a name. Empty elsewhere.
    pub common_nouns: &'static [&'static str],
    /// Lowercase elided words whose apostrophe separates them from a following name, as in “d'Élodie”.
    pub elisions: &'static [&'static str],
    /// Speech tags invert verb and pronoun (“dit-il”) and may sit inside the quotation:
    /// « Oui, dit-il, je viens. »
    pub inverted_tags: bool,
}

impl LanguagePack {
    /// Whether this is the English reader, whose resolver attributes pronoun speech tags.
    pub(crate) fn is_english(&self) -> bool {
        std::ptr::eq(self, &ENGLISH) || std::ptr::eq(self, &ENGLISH_TRAINED)
    }

    pub(super) fn is_genitive_link(&self, word: &str) -> bool {
        word.eq_ignore_ascii_case(self.genitive_link)
            || self
                .genitive_contractions
                .iter()
                .any(|c| word.eq_ignore_ascii_case(c))
    }
}

/// Entries at the end of [`SPEECH_VERBS`] added after the speaker model was trained.
const VERBS_SINCE_TRAINING: usize = 101;

/// English speech verbs. The speaker model's reader leaves out the last [`VERBS_SINCE_TRAINING`].
const SPEECH_VERBS: &[&str] = &[
    "said",
    "says",
    "asked",
    "asks",
    "cried",
    "cries",
    "replied",
    "replies",
    "answered",
    "answers",
    "exclaimed",
    "exclaims",
    "shouted",
    "shouts",
    "called",
    "calls",
    "whispered",
    "whispers",
    "continued",
    "continues",
    "interrupted",
    "interrupts",
    "inquired",
    "inquires",
    "demanded",
    "demands",
    "returned",
    "rejoined",
    "added",
    "adds",
    "repeated",
    "pronounced",
    "hallooed",
    "screamed",
    "muttered",
    "murmured",
    "observed",
    "remarked",
    "retorted",
    "sobbed",
    "snapped",
    "growled",
    "laughed",
    "began",
    "pleaded",
    "urged",
    "insisted",
    "declared",
    "resumed",
    "told",
    "tells",
    "warned",
    "warns",
    "assured",
    "begged",
    "reminded",
    "ordered",
    "suggested",
    "pursued",
    "persisted",
    "lied",
    "responded",
    "responds",
    "explained",
    "explains",
    "protested",
    "yelled",
    "yells",
    "announced",
    "agreed",
    "agrees",
    "concluded",
    "stammered",
    "stuttered",
    "queried",
    "enquired",
    "questioned",
    "interposed",
    "interjected",
    "complained",
    "clarified",
    "elaborated",
    "commented",
    "objected",
    "admitted",
    "commanded",
    "ventured",
    "echoed",
    "shrieked",
    "roared",
    "gasped",
    "sighed",
    "groaned",
    "moaned",
    "grumbled",
    "mused",
    "chuckled",
    "sneered",
    "ejaculated",
    "assented",
    "cautioned",
    "drawled",
    "wailed",
    "spluttered",
    "bellowed",
    "thundered",
    "chorused",
    "quoted",
    "mumbled",
    "hissed",
    "snarled",
    "giggled",
    "whined",
    "croaked",
    "barked",
    "panted",
    "faltered",
    "piped",
    "acknowledged",
    "affirmed",
    "asserted",
    "confessed",
    "confided",
    "corrected",
    "countered",
    "implored",
    "entreated",
    "lamented",
    "mocked",
    "prompted",
    "promised",
    "proposed",
    "reasoned",
    "recited",
    "reported",
    "scoffed",
    "scolded",
    "snorted",
    "stated",
    "taunted",
    "teased",
    "volunteered",
    "vowed",
    "wondered",
    "whimpered",
    "jeered",
    "chided",
    "grunted",
    "boasted",
    "bawled",
    "breathed",
    "jested",
    "joked",
    "reassured",
    "apologized",
    "apologised",
    "babbled",
    "murmurs",
    "mutters",
];

const ENGLISH_PACK: LanguagePack = LanguagePack {
    sentence_openers: SENTENCE_OPENERS,
    function_words: FUNCTION_WORDS,
    name_particles: NAME_PARTICLES,
    honorifics: HONORIFICS,
    honorific_qualifiers: HONORIFIC_QUALIFIERS,
    pronouns: PRONOUNS,
    masculine_pronouns: &["he", "him", "his"],
    feminine_pronouns: &["she", "her"],
    neuter_pronouns: &["it", "its"],
    plural_pronouns: &["they", "them", "their"],
    masculine_titles: &["mr", "mister", "sir", "lord"],
    feminine_titles: &["mrs", "ms", "miss", "dame", "lady"],
    determiners: &["the", "a", "an"],
    deictic_pronouns: &[
        "i",
        "me",
        "my",
        "mine",
        "myself",
        "you",
        "your",
        "yours",
        "yourself",
        "we",
        "us",
        "our",
        "ours",
        "ourselves",
    ],
    resuming_verbs: &["continued", "resumed", "pursued", "persisted"],
    speech_verbs: SPEECH_VERBS,
    subject_pronouns: &["he", "she", "it", "they"],
    clause_openers: &[
        "after", "although", "and", "as", "because", "before", "but", "if", "or", "since", "so",
        "that", "then", "though", "unless", "until", "when", "where", "whether", "while", "whilst",
        "yet",
    ],
    locative_prepositions: &[
        "at", "in", "near", "into", "within", "upon", "beyond", "outside", "inside", "across",
    ],
    temporal_names: &[
        "january",
        "february",
        "march",
        "april",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "mondays",
        "tuesdays",
        "wednesdays",
        "thursdays",
        "fridays",
        "saturdays",
        "sundays",
        "christmas",
        "easter",
        "michaelmas",
        "lady day",
        "midsummer",
    ],
    abbreviations: ABBREVIATIONS,
    ambiguous_abbreviations: AMBIGUOUS_ABBREVIATIONS,
    possessive_nouns: POSSESSIVE_NOUNS,
    possessive_copulas: POSSESSIVE_COPULAS,
    appositive_modifiers: APPOSITIVE_MODIFIERS,
    suspending_words: SUSPENDING_WORDS,
    negators: NEGATORS,
    single_filler_relations: SINGLE_FILLER_RELATIONS,
    negation_clitic: "n't",
    infinitive_marker: "to",
    possessive_clitic: "'s",
    genitive_link: "of",
    phrase_conjunction: " and ",
    relative_opener: ", who ",
    verb_rules: VERB_RULES,
    relative_rules: RELATIVE_RULES,
    phrase_rules: phrases::PHRASE_RULES,
    phrase_fillers: phrases::PHRASE_FILLERS,
    phrase_trailers: phrases::PHRASE_TRAILERS,
    place_heads: names::PLACE_HEADS,
    org_heads: names::ORG_HEADS,
    place_leads: names::PLACE_LEADS,
    place_names: names::PLACE_NAMES,
    thing_names: names::THING_NAMES,
    possessive_pronouns: &["his", "her", "my", "our"],
    first_person_pronouns: &["i", "me", "my", "mine", "myself", "our"],
    plural_nouns: PLURAL_NOUNS,
    plural_copulas: &["are", "were"],
    plural_modifiers: &[
        "close", "longtime", "lifelong", "very", "great", "real", "true",
    ],
    object_followers: &[
        "at",
        "in",
        "on",
        "to",
        "with",
        "for",
        "from",
        "and",
        "but",
        "as",
        "when",
        "after",
        "before",
        "while",
        "again",
        "once",
        "too",
        "there",
        "here",
        "today",
        "later",
        "that",
        "because",
        "until",
        "by",
        "outside",
        "inside",
        "yesterday",
        "tonight",
    ],
    possessive_tails: &[
        "for", "since", "during", "until", "when", "while", "before", "after", "at", "in", "from",
        "once", "then", "now", "there", "here", "too", "again", "as", "by", "that", "who",
    ],
    section_words: &[],
    genitive_contractions: &[],
    dash_dialogue: false,
    common_nouns: &[],
    elisions: &[],
    inverted_tags: false,
};

pub static ENGLISH: LanguagePack = ENGLISH_PACK;

/// English as the speaker model's training reader read it.
pub(crate) static ENGLISH_TRAINED: LanguagePack = LanguagePack {
    speech_verbs: SPEECH_VERBS
        .split_at(SPEECH_VERBS.len() - VERBS_SINCE_TRAINING)
        .0,
    sentence_openers: SENTENCE_OPENERS
        .split_at(SENTENCE_OPENERS.len() - OPENERS_SINCE_TRAINING)
        .0,
    ..ENGLISH_PACK
};

#[rustfmt::skip]
const SENTENCE_OPENERS: &[&str] = &[
    "a", "after", "again", "all", "although", "an", "and", "another", "any", "are", "as", "at",
    "because", "before", "both", "but", "by", "did", "do", "does", "each", "either", "even",
    "every", "for", "from", "had", "has", "have", "he", "her", "here", "him", "his", "how",
    "however", "if",
    "in", "indeed", "instead", "well", "oh", "ah", "yes", "aye", "nay", "hush", "thanks", "hello", "alas", "pray", "dear", "is", "its", "just", "later", "maybe", "meanwhile", "my", "neither",
    "never", "no", "nor", "not", "now", "of", "often", "on", "once", "only", "or", "our",
    "perhaps", "since", "so", "some", "sometimes", "soon", "still", "suddenly", "that", "the",
    "she", "their", "them", "then", "there", "these", "they", "this", "those", "though", "to",
    "today", "tomorrow",
    "tonight", "was", "were", "what", "when", "where", "which", "while", "who", "whom", "whose",
    "why", "with", "yesterday", "yet", "your",
    "about", "above", "across", "against", "along", "among", "amongst", "around", "behind", "below", "beneath", "beside", "besides", "between", "beyond", "down", "during", "inside", "into", "near", "off", "out", "outside", "over", "past", "through", "throughout", "toward", "towards", "under", "until", "up", "upon", "within", "without",
    "unless", "except", "than", "whatever", "whenever", "wherever", "whoever", "whether",
    "actually", "afterward", "afterwards", "apparently", "briefly", "carefully", "certainly",
    "clearly", "evidently", "eventually", "finally", "fortunately", "gently", "gradually",
    "immediately", "obviously", "possibly", "presently", "presumably", "probably", "quickly",
    "quietly", "reportedly", "silently", "slowly", "softly", "supposedly", "surely",
    "unfortunately",
    "nothing", "everything", "something", "anything", "everyone", "everybody", "someone",
    "somebody", "nobody", "anyone", "anybody", "none",
    "good", "goodness", "great", "heavens", "damn", "hell", "okay", "yeah", "hey", "sorry", "please",
    "stop", "wait", "look", "listen",
    "according", "already", "can", "could", "luckily", "might", "must", "one", "poor", "rumor", "rumour", "shall", "should", "would",
    "ask", "call", "come", "get", "give", "go", "keep", "leave", "let", "like", "say", "see", "take",
    "tell", "thank", "think",
    // The speaker model was trained before the words below were added.
    "meantime", "having", "being", "seeing", "finding", "hearing", "moreover", "furthermore", "nevertheless", "nonetheless", "notwithstanding", "therefore",
    "thus", "hence", "likewise", "accordingly", "consequently", "lastly", "firstly", "secondly",
    "thirdly", "otherwise", "anyhow", "anyway", "truly", "verily", "naturally", "happily",
    "unhappily", "doubtless", "undoubtedly", "usually", "generally", "occasionally", "formerly",
    "instantly", "upstairs", "downstairs", "overhead", "yonder", "elsewhere", "somewhere",
    "everywhere", "nowhere", "whichever", "whereupon", "whereas", "whence", "hitherto",
    "henceforth", "thereupon", "thereafter", "providing", "granted", "capital", "nonsense",
    "rubbish", "splendid", "bravo", "goodbye", "farewell", "welcome", "curious", "odd", "dead",
    "darling", "dearest", "sweetheart", "wal", "waal", "hereupon", "amid", "mostly", "aha",
];
const OPENERS_SINCE_TRAINING: usize = 74;

const FUNCTION_WORDS: &[&str] = &[
    "footnote",
    "illustration",
    "such",
    "thee",
    "thine",
    "thou",
    "thy",
    "ye",
    "although",
    "and",
    "as",
    "because",
    "but",
    "by",
    "did",
    "does",
    "for",
    "from",
    "had",
    "has",
    "have",
    "he",
    "here",
    "him",
    "how",
    "if",
    "in",
    "into",
    "is",
    "nor",
    "not",
    "of",
    "or",
    "she",
    "than",
    "that",
    "them",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "though",
    "to",
    "unless",
    "until",
    "upon",
    "was",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "whose",
    "why",
    "with",
    "without",
];

const NAME_PARTICLES: &[&str] = &[
    "de", "del", "della", "der", "des", "di", "du", "la", "le", "van", "von", "af", "ter", "bin",
    "ibn", "bint", "ap", "ferch", "mac", "al", "da", "dos", "das", "y",
];

#[rustfmt::skip]
const HONORIFICS: &[&str] = &[
    "mr", "mrs", "ms", "miss", "mister", "dr", "doctor", "sir", "dame", "lady", "lord",
    "captain", "capt", "colonel", "col", "reverend", "rev", "professor", "prof",
    "sergeant", "sgt", "lieutenant", "admiral", "bishop", "cardinal",
    "judge", "dean", "officer", "detective", "inspector", "senator", "governor", "mayor",
    "coach", "pastor", "principal", "nurse", "deputy",
    "hon", "honourable", "honorable",
];

const HONORIFIC_QUALIFIERS: &[&str] = &["right", "most", "very"];

const PRONOUNS: &[&str] = &[
    "he", "she", "they", "him", "her", "them", "his", "their", "it",
];

const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "rev", "fr", "sr", "jr", "st", "hon", "msgr", "lt", "capt",
    "col", "gen", "sgt", "maj", "adm", "cmdr", "gov", "sen", "rep", "det", "insp", "supt", "etc",
    "vs", "viz", "cf", "ibid", "approx", "inc", "ltd", "co", "corp", "dept", "univ", "mt", "ft",
    "blvd", "vol", "pp", "mx", "pvt", "cpl", "lcpl", "spc", "ssgt", "msgt", "ens", "cdr", "brig",
    "esq", "messrs", "mme", "mlle", "sra", "srta",
];

/// Words that are also ordinary words or names: an abbreviation only when a
/// lowercase word or a digit follows ("no. 5", "et al. said").
const AMBIGUOUS_ABBREVIATIONS: &[&str] = &["al", "est", "min", "max", "ave", "no", "ed", "fig"];

// Each tuple maps “X is Y's noun” to relation(X, Y) and a base confidence.
const POSSESSIVE_NOUNS: &[(&str, &str, f32)] = &[
    // Match hyphenated nouns before their component stems.
    (
        "mother-in-law",
        "mother_in_law_of",
        base::POSSESSIVE_FACTUAL,
    ),
    (
        "father-in-law",
        "father_in_law_of",
        base::POSSESSIVE_FACTUAL,
    ),
    (
        "sister-in-law",
        "sister_in_law_of",
        base::POSSESSIVE_FACTUAL,
    ),
    (
        "brother-in-law",
        "brother_in_law_of",
        base::POSSESSIVE_FACTUAL,
    ),
    ("ex-wife", "ex_wife_of", base::POSSESSIVE_FACTUAL),
    ("ex-husband", "ex_husband_of", base::POSSESSIVE_FACTUAL),
    ("sister", "sister_of", base::POSSESSIVE_FACTUAL),
    ("brother", "brother_of", base::POSSESSIVE_FACTUAL),
    ("mother", "mother_of", base::POSSESSIVE_FACTUAL),
    ("father", "father_of", base::POSSESSIVE_FACTUAL),
    ("grandmother", "grandmother_of", base::POSSESSIVE_FACTUAL),
    ("grandfather", "grandfather_of", base::POSSESSIVE_FACTUAL),
    ("daughter", "daughter_of", base::POSSESSIVE_FACTUAL),
    ("son", "son_of", base::POSSESSIVE_FACTUAL),
    ("wife", "wife_of", base::POSSESSIVE_FACTUAL),
    ("husband", "husband_of", base::POSSESSIVE_FACTUAL),
    ("cousin", "cousin_of", base::POSSESSIVE_FACTUAL),
    ("aunt", "aunt_of", base::POSSESSIVE_FACTUAL),
    ("uncle", "uncle_of", base::POSSESSIVE_FACTUAL),
    ("niece", "niece_of", base::POSSESSIVE_FACTUAL),
    ("nephew", "nephew_of", base::POSSESSIVE_FACTUAL),
    ("widow", "widow_of", base::POSSESSIVE_FACTUAL),
    ("stepmother", "stepmother_of", base::POSSESSIVE_FACTUAL),
    ("stepfather", "stepfather_of", base::POSSESSIVE_FACTUAL),
    ("stepdaughter", "stepdaughter_of", base::POSSESSIVE_FACTUAL),
    ("stepson", "stepson_of", base::POSSESSIVE_FACTUAL),
    ("stepsister", "stepsister_of", base::POSSESSIVE_FACTUAL),
    ("stepbrother", "stepbrother_of", base::POSSESSIVE_FACTUAL),
    (
        "granddaughter",
        "granddaughter_of",
        base::POSSESSIVE_FACTUAL,
    ),
    ("grandson", "grandson_of", base::POSSESSIVE_FACTUAL),
    ("godmother", "godmother_of", base::POSSESSIVE_FACTUAL),
    ("godfather", "godfather_of", base::POSSESSIVE_FACTUAL),
    ("godson", "godson_of", base::POSSESSIVE_FACTUAL),
    ("goddaughter", "goddaughter_of", base::POSSESSIVE_FACTUAL),
    ("twin", "twin_of", base::POSSESSIVE_FACTUAL),
    ("fiance", "fiance_of", base::POSSESSIVE_FACTUAL),
    ("fiancee", "fiance_of", base::POSSESSIVE_FACTUAL),
    ("fiancé", "fiance_of", base::POSSESSIVE_FACTUAL),
    ("fiancée", "fiance_of", base::POSSESSIVE_FACTUAL),
    ("girlfriend", "girlfriend_of", base::POSSESSIVE_FACTUAL),
    ("boyfriend", "boyfriend_of", base::POSSESSIVE_FACTUAL),
    ("partner", "partner_of", base::POSSESSIVE_STANCE),
    ("boss", "boss_of", base::POSSESSIVE_FACTUAL),
    ("colleague", "colleague_of", base::POSSESSIVE_STANCE),
    ("coworker", "coworker_of", base::POSSESSIVE_STANCE),
    ("roommate", "roommate_of", base::POSSESSIVE_STANCE),
    ("classmate", "classmate_of", base::POSSESSIVE_STANCE),
    ("neighbor", "neighbor_of", base::POSSESSIVE_STANCE),
    ("neighbour", "neighbor_of", base::POSSESSIVE_STANCE),
    ("landlord", "landlord_of", base::POSSESSIVE_FACTUAL),
    ("tenant", "tenant_of", base::POSSESSIVE_FACTUAL),
    ("patient", "patient_of", base::POSSESSIVE_FACTUAL),
    ("doctor", "doctor_of", base::POSSESSIVE_FACTUAL),
    ("therapist", "therapist_of", base::POSSESSIVE_FACTUAL),
    ("lawyer", "lawyer_of", base::POSSESSIVE_FACTUAL),
    ("client", "client_of", base::POSSESSIVE_FACTUAL),
    ("assistant", "assistant_of", base::POSSESSIVE_FACTUAL),
    ("sponsor", "sponsor_of", base::POSSESSIVE_FACTUAL),
    ("ex", "ex_of", base::POSSESSIVE_FACTUAL),
    ("guardian", "guardian_of", base::POSSESSIVE_FACTUAL),
    ("employer", "employer_of", base::POSSESSIVE_FACTUAL),
    ("servant", "servant_of", base::POSSESSIVE_FACTUAL),
    ("master", "master_of", base::POSSESSIVE_FACTUAL),
    ("teacher", "teacher_of", base::POSSESSIVE_FACTUAL),
    ("student", "student_of", base::POSSESSIVE_FACTUAL),
    ("pupil", "pupil_of", base::POSSESSIVE_FACTUAL),
    ("apprentice", "apprentice_of", base::POSSESSIVE_FACTUAL),
    ("mentor", "mentors", base::POSSESSIVE_FACTUAL),
    ("friend", "friend_of", base::POSSESSIVE_STANCE),
    ("enemy", "enemy_of", base::POSSESSIVE_STANCE),
    ("rival", "rival_of", base::POSSESSIVE_STANCE),
    ("lover", "lover_of", base::POSSESSIVE_STANCE),
    ("companion", "companion_of", base::POSSESSIVE_STANCE),
    ("ally", "ally_of", base::POSSESSIVE_STANCE),
    ("acquaintance", "acquaintance_of", base::POSSESSIVE_STANCE),
];

const PLURAL_NOUNS: &[(&str, &str, f32)] = &[
    ("sisters", "sister_of", base::POSSESSIVE_FACTUAL),
    ("brothers", "brother_of", base::POSSESSIVE_FACTUAL),
    ("siblings", "sibling_of", base::POSSESSIVE_FACTUAL),
    ("cousins", "cousin_of", base::POSSESSIVE_FACTUAL),
    ("twins", "twin_of", base::POSSESSIVE_FACTUAL),
    ("married", "spouse_of", base::POSSESSIVE_FACTUAL),
    ("friends", "friend_of", base::POSSESSIVE_STANCE),
    ("lovers", "lover_of", base::POSSESSIVE_STANCE),
    ("partners", "partner_of", base::POSSESSIVE_STANCE),
    ("colleagues", "colleague_of", base::POSSESSIVE_STANCE),
    ("coworkers", "coworker_of", base::POSSESSIVE_STANCE),
    ("roommates", "roommate_of", base::POSSESSIVE_STANCE),
    ("neighbors", "neighbor_of", base::POSSESSIVE_STANCE),
    ("neighbours", "neighbor_of", base::POSSESSIVE_STANCE),
    ("classmates", "classmate_of", base::POSSESSIVE_STANCE),
    ("rivals", "rival_of", base::POSSESSIVE_STANCE),
    ("enemies", "enemy_of", base::POSSESSIVE_STANCE),
    ("allies", "ally_of", base::POSSESSIVE_STANCE),
];

const POSSESSIVE_COPULAS: &[&str] = &["is", "was"];

#[rustfmt::skip]
const APPOSITIVE_MODIFIERS: &[&str] = &[
    "the", "a", "an", "this", "that",
    "his", "her", "their", "its", "my", "our", "your",
    "old", "young", "little", "poor", "dear", "late", "good",
    "younger", "older", "elder", "eldest", "youngest", "oldest", "best", "closest", "only",
    "twin", "adopted", "biological", "favorite", "own", "new",
];

const SUSPENDING_WORDS: &[&str] = &[
    "if", "unless", "whether", "could", "would", "might", "may", "should",
];

const NEGATORS: &[&str] = &["not", "never", "no", "nor", "neither"];

const SINGLE_FILLER_RELATIONS: &[&str] = &["mother_of", "father_of"];

const VERB_RULES: &[VerbRule] = &[
    VerbRule {
        marker: " mentor",
        also: None,
        passive_marker: Some(" by"),
        relation: "mentors",
        rule: "verb-mentor-pattern",
        base: base::VERB,
    },
    VerbRule {
        marker: " work",
        also: Some(" at"),
        passive_marker: None,
        relation: "works_at",
        rule: "verb-works-at-pattern",
        base: base::VERB,
    },
];

const RELATIVE_RULES: &[VerbRule] = &[
    VerbRule {
        marker: "work",
        also: Some("at"),
        passive_marker: None,
        relation: "works_at",
        rule: "relative-works-at-pattern",
        base: base::RELATIVE_CLAUSE,
    },
    VerbRule {
        marker: "mentor",
        also: None,
        passive_marker: None,
        relation: "mentors",
        rule: "relative-mentor-pattern",
        base: base::RELATIVE_CLAUSE,
    },
];

#[cfg(test)]
mod tests {
    use super::ENGLISH;

    #[test]
    fn every_resuming_verb_is_a_speech_verb() {
        for verb in ENGLISH.resuming_verbs {
            assert!(ENGLISH.speech_verbs.contains(verb), "{verb}");
        }
    }
}
