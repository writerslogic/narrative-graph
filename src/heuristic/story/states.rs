use super::page::{Page, Sentence};
use crate::{
    CharacterTrait, Feeling, KnowledgeChange, KnowledgeStep, Possession, PossessionKind, TraitKind,
    Untruth, UntruthKind,
};

/// Words that tell of a feeling, with the feeling they tell of.
const FEELINGS: &[(&str, &str)] = &[
    ("afraid", "fear"),
    ("frightened", "fear"),
    ("scared", "fear"),
    ("terrified", "fear"),
    ("alarmed", "fear"),
    ("angry", "anger"),
    ("furious", "anger"),
    ("enraged", "anger"),
    ("indignant", "anger"),
    ("annoyed", "annoyance"),
    ("irritated", "annoyance"),
    ("vexed", "annoyance"),
    ("happy", "happiness"),
    ("delighted", "delight"),
    ("glad", "gladness"),
    ("overjoyed", "joy"),
    ("joyful", "joy"),
    ("sad", "sadness"),
    ("unhappy", "sadness"),
    ("miserable", "misery"),
    ("wretched", "misery"),
    ("melancholy", "sadness"),
    ("heartbroken", "grief"),
    ("ashamed", "shame"),
    ("embarrassed", "embarrassment"),
    ("humiliated", "humiliation"),
    ("jealous", "jealousy"),
    ("envious", "envy"),
    ("proud", "pride"),
    ("surprised", "surprise"),
    ("astonished", "astonishment"),
    ("amazed", "astonishment"),
    ("startled", "surprise"),
    ("shocked", "shock"),
    ("disgusted", "disgust"),
    ("disappointed", "disappointment"),
    ("lonely", "loneliness"),
    ("anxious", "anxiety"),
    ("nervous", "nervousness"),
    ("worried", "worry"),
    ("uneasy", "unease"),
    ("relieved", "relief"),
    ("grateful", "gratitude"),
    ("thankful", "gratitude"),
    ("bored", "boredom"),
    ("puzzled", "confusion"),
    ("bewildered", "confusion"),
    ("excited", "excitement"),
    ("impatient", "impatience"),
    ("amused", "amusement"),
    ("horrified", "horror"),
];
const FEELING_VERBS: &[(&str, &str)] = &[
    ("feared", "fear"),
    ("dreaded", "dread"),
    ("loved", "love"),
    ("adored", "love"),
    ("hated", "hatred"),
    ("detested", "hatred"),
    ("loathed", "hatred"),
    ("despised", "contempt"),
    ("envied", "envy"),
    ("pitied", "pity"),
    ("admired", "admiration"),
    ("resented", "resentment"),
];
const FEELING_NOUNS: &[&str] = &[
    "fear",
    "anger",
    "rage",
    "joy",
    "delight",
    "grief",
    "shame",
    "horror",
    "terror",
    "astonishment",
    "surprise",
    "relief",
    "disgust",
    "excitement",
    "indignation",
    "jealousy",
    "despair",
    "pity",
    "envy",
    "pride",
];

/// How a person comes to stand to a fact.
const KNOWLEDGE: &[(&str, KnowledgeStep)] = &[
    ("learned that", KnowledgeStep::Learns),
    ("learnt that", KnowledgeStep::Learns),
    ("discovered that", KnowledgeStep::Learns),
    ("found out that", KnowledgeStep::Learns),
    ("found out", KnowledgeStep::Learns),
    ("realized that", KnowledgeStep::Learns),
    ("realised that", KnowledgeStep::Learns),
    ("was told that", KnowledgeStep::Learns),
    ("were told that", KnowledgeStep::Learns),
    ("heard that", KnowledgeStep::Learns),
    ("knew that", KnowledgeStep::Knows),
    ("was aware that", KnowledgeStep::Knows),
    ("had no idea", KnowledgeStep::Unaware),
    ("was unaware", KnowledgeStep::Unaware),
    ("were unaware", KnowledgeStep::Unaware),
    ("was ignorant", KnowledgeStep::Unaware),
    ("concealed", KnowledgeStep::Hides),
    ("kept secret", KnowledgeStep::Hides),
    ("hid the fact", KnowledgeStep::Hides),
    ("hid the truth", KnowledgeStep::Hides),
];

const TRAITS: &[(TraitKind, &[&str])] = &[
    (
        TraitKind::Looks,
        &[
            "tall",
            "handsome",
            "beautiful",
            "pretty",
            "ugly",
            "stout",
            "thin",
            "slender",
            "fat",
            "short",
            "bald",
            "plain",
            "lean",
            "gaunt",
            "plump",
            "bearded",
        ],
    ),
    (
        TraitKind::Age,
        &["old", "young", "elderly", "middle-aged", "aged"],
    ),
    (TraitKind::Wealth, &["rich", "wealthy", "poor", "penniless"]),
    (
        TraitKind::Health,
        &["blind", "deaf", "lame", "crippled", "consumptive", "dumb"],
    ),
    (
        TraitKind::Character,
        &[
            "kind",
            "cruel",
            "generous",
            "selfish",
            "honest",
            "shy",
            "proud",
            "vain",
            "clever",
            "stupid",
            "brave",
            "cowardly",
            "lazy",
            "stubborn",
            "ambitious",
            "timid",
            "gentle",
            "greedy",
            "obstinate",
            "good-natured",
            "wise",
            "foolish",
            "ignorant",
        ],
    ),
];
const JOBS: &[&str] = &[
    "carpenter",
    "doctor",
    "physician",
    "surgeon",
    "lawyer",
    "solicitor",
    "clerk",
    "teacher",
    "schoolmaster",
    "governess",
    "servant",
    "maid",
    "housekeeper",
    "butler",
    "cook",
    "coachman",
    "gardener",
    "farmer",
    "blacksmith",
    "miller",
    "baker",
    "butcher",
    "tailor",
    "sailor",
    "soldier",
    "captain",
    "colonel",
    "major",
    "priest",
    "clergyman",
    "parson",
    "curate",
    "vicar",
    "minister",
    "nurse",
    "merchant",
    "banker",
    "shopkeeper",
    "innkeeper",
    "policeman",
    "detective",
    "inspector",
    "judge",
    "painter",
    "artist",
    "musician",
    "poet",
    "writer",
    "journalist",
    "engineer",
    "fisherman",
    "shepherd",
    "weaver",
    "secretary",
];
const OBJECTS: &[&str] = &[
    "letter",
    "letters",
    "note",
    "telegram",
    "key",
    "keys",
    "ring",
    "knife",
    "dagger",
    "sword",
    "gun",
    "pistol",
    "revolver",
    "rifle",
    "money",
    "purse",
    "wallet",
    "coin",
    "coins",
    "watch",
    "necklace",
    "bracelet",
    "locket",
    "jewel",
    "jewels",
    "diamond",
    "diamonds",
    "pearls",
    "book",
    "diary",
    "map",
    "photograph",
    "portrait",
    "picture",
    "box",
    "bag",
    "trunk",
    "bottle",
    "packet",
    "parcel",
    "package",
    "document",
    "documents",
    "will",
    "ticket",
    "horse",
    "lantern",
    "lamp",
    "umbrella",
    "handkerchief",
    "glove",
    "gloves",
    "flowers",
    "rose",
    "basket",
    "bundle",
    "cheque",
    "check",
    "sovereign",
    "shilling",
    "shillings",
    "pounds",
    "dollars",
];
const POSSESSION: &[(&str, PossessionKind)] = &[
    ("took", PossessionKind::Takes),
    ("stole", PossessionKind::Takes),
    ("seized", PossessionKind::Takes),
    ("snatched", PossessionKind::Takes),
    ("received", PossessionKind::Takes),
    ("lost", PossessionKind::Loses),
    ("dropped", PossessionKind::Loses),
    ("found", PossessionKind::Finds),
    ("bought", PossessionKind::Buys),
    ("purchased", PossessionKind::Buys),
    ("sold", PossessionKind::Sells),
    ("hid", PossessionKind::Hides),
    ("concealed", PossessionKind::Hides),
    ("broke", PossessionKind::Breaks),
    ("smashed", PossessionKind::Breaks),
    ("tore", PossessionKind::Breaks),
    ("carried", PossessionKind::Has),
    ("held", PossessionKind::Has),
];
const DETERMINERS: &[&str] = &[
    "the", "a", "an", "his", "her", "my", "their", "this", "that", "some",
];

#[derive(Default)]
pub(super) struct States {
    pub feelings: Vec<Feeling>,
    pub knowledge: Vec<KnowledgeChange>,
    pub traits: Vec<CharacterTrait>,
    pub possessions: Vec<Possession>,
    pub untruths: Vec<Untruth>,
}

pub(super) fn read(page: &Page) -> States {
    static TRIGGERS: std::sync::OnceLock<std::collections::HashSet<&str>> =
        std::sync::OnceLock::new();
    let triggers = TRIGGERS.get_or_init(|| {
        FEELINGS
            .iter()
            .chain(FEELING_VERBS)
            .map(|pair| pair.0)
            .chain(FEELING_NOUNS.iter().copied())
            .chain(JOBS.iter().copied())
            .chain(TRAITS.iter().flat_map(|(_, words)| words.iter().copied()))
            .chain(POSSESSION.iter().map(|pair| pair.0))
            .chain(
                KNOWLEDGE
                    .iter()
                    .map(|(phrase, _)| phrase.split(' ').next().unwrap()),
            )
            .chain(["know", "known"])
            .collect()
    });
    let mut found = States::default();
    for sentence in page.paragraphs.iter().flat_map(|p| &p.sentences) {
        // What is asked or supposed is no fact about anybody.
        let open = page.at(sentence.span).ends_with('?')
            || matches!(
                page.lower(sentence.words[0]).as_ref(),
                "if" | "unless" | "suppose" | "perhaps" | "had" | "were"
            );
        if open {
            continue;
        }
        for i in 0..sentence.words.len() {
            let word = page.lower(sentence.words[i]);
            if !triggers.contains(word.as_ref()) {
                continue;
            }
            found.feelings.extend(feeling(page, sentence, i, &word));
            found.traits.extend(quality(page, sentence, i, &word));
            if !sentence.spoken {
                found.knowledge.extend(knowledge(page, sentence, i, &word));
                found
                    .possessions
                    .extend(possession(page, sentence, i, &word));
            }
        }
    }
    for given in &page.document.transfers {
        found.possessions.push(Possession {
            thing: given.object_span,
            kind: PossessionKind::Gives,
            from: Some(given.giver.clone()),
            to: Some(given.receiver.clone()),
            trigger: given.trigger,
        });
    }
    found.possessions.sort_by_key(|p| (p.trigger, p.thing));
    found.untruths = untruths(page);
    found
}

fn copula_before(page: &Page, sentence: &Sentence, index: usize) -> bool {
    (index.saturating_sub(4)..index).any(|i| {
        let word = page.lower(sentence.words[i]);
        matches!(
            word.as_ref(),
            "am" | "is"
                | "was"
                | "were"
                | "been"
                | "felt"
                | "grew"
                | "became"
                | "looked"
                | "seemed"
        )
    })
}

fn feeling(page: &Page, sentence: &Sentence, i: usize, word: &str) -> Option<Feeling> {
    let named = |list: &[(&str, &'static str)]| list.iter().find(|(w, _)| *w == word).map(|p| p.1);

    let (emotion, person) = if let Some(emotion) = named(FEELINGS) {
        if !copula_before(page, sentence, i) {
            return None;
        }
        // "I'm afraid it's late" regrets; it does not fear.
        if sentence.spoken && matches!(word, "afraid" | "glad" | "happy" | "sad") {
            return None;
        }
        (emotion, page.subject(sentence, i)?)
    } else if let Some(emotion) = named(FEELING_VERBS) {
        (emotion, page.subject(sentence, i)?)
    } else if FEELING_NOUNS.contains(&word) && i > 0 && page.lower(sentence.words[i - 1]) == "with"
    {
        let &emotion = FEELING_NOUNS.iter().find(|&&noun| noun == word)?;
        (emotion, page.distant_subject(sentence, i - 1)?)
    } else {
        return None;
    };
    // "feared she would" fears an event, not her.
    let toward = page.object(sentence, i).filter(|other| {
        let word = page.lower(other.span);
        other.id != person.id && !matches!(word.as_ref(), "he" | "she" | "they" | "we" | "i")
    });
    Some(Feeling {
        character: person.id.clone(),
        emotion: emotion.to_owned(),
        trigger: sentence.words[i],
        toward: toward.map(|other| other.id.clone()),
        spoken: sentence.spoken,
    })
}

fn knowledge(page: &Page, sentence: &Sentence, i: usize, word: &str) -> Option<KnowledgeChange> {
    let (step, cue) = if word == "know" || word == "known" {
        // "did not know that ...", "had never known that ..."
        let no = page.denied(sentence, i)?;
        // "I don't know how to put it" is the teller talking.
        if matches!(page.lower(sentence.words[no]).as_ref(), "don't" | "doesn't") {
            return None;
        }
        (
            KnowledgeStep::Unaware,
            [sentence.words[no][0], sentence.words[i][1]],
        )
    } else {
        static INDEX: std::sync::OnceLock<
            std::collections::BTreeMap<&str, Vec<(&str, KnowledgeStep)>>,
        > = std::sync::OnceLock::new();
        INDEX
            .get_or_init(|| {
                let mut map = std::collections::BTreeMap::<_, Vec<_>>::new();
                for &(phrase, step) in KNOWLEDGE {
                    map.entry(phrase.split(' ').next().unwrap())
                        .or_default()
                        .push((phrase, step));
                }
                map
            })
            .get(word)?
            .iter()
            .find_map(|&(phrase, step)| page.reads(sentence, i, phrase).map(|span| (step, span)))?
    };
    let start = sentence.words.iter().position(|w| w[0] == cue[0])?;
    let person = page.subject(sentence, start)?;
    let next = sentence.words.iter().position(|w| w[0] >= cue[1])?;
    Some(KnowledgeChange {
        character: person.id.clone(),
        step,
        cue,
        content: page.rest(sentence, next)?,
    })
}

fn quality(page: &Page, sentence: &Sentence, i: usize, word: &str) -> Option<CharacterTrait> {
    let before = i.checked_sub(1)?;
    let job =
        JOBS.contains(&word) && matches!(page.lower(sentence.words[before]).as_ref(), "a" | "an");
    let kind = if job {
        TraitKind::Job
    } else {
        TRAITS.iter().find(|(_, words)| words.contains(&word))?.0
    };
    let copula = |j: usize| {
        matches!(
            page.lower(sentence.words[j]).as_ref(),
            "am" | "is" | "was" | "were"
        )
    };
    let link = (i.saturating_sub(4)..i).rev().find(|&j| copula(j))?;
    // "was tall", "was a tall man", not "was so kind as to" or "was old Tom's".
    let next = sentence.words.get(i + 1).map(|&w| page.lower(w));
    let attributive = matches!(
        next.as_deref(),
        Some("man" | "woman" | "boy" | "girl" | "gentleman" | "lady" | "fellow" | "person" | "and")
    );
    let ends = sentence.words.get(i + 1).map_or(true, |w| {
        !page.at([sentence.words[i][1], w[0]]).trim().is_empty()
    });
    let excess = (link + 1..i).any(|j| {
        matches!(
            page.lower(sentence.words[j]).as_ref(),
            "too" | "so" | "as" | "how" | "not"
        )
    });
    if excess || !(attributive || ends || job) {
        return None;
    }
    // "when I was young", "whether he was rich" say nothing of now.
    let doubtful = (link.saturating_sub(4)..link).any(|j| {
        matches!(
            page.lower(sentence.words[j]).as_ref(),
            "when" | "whether" | "if"
        )
    });
    let person = page.subject(sentence, link).filter(|_| !doubtful)?;
    // "seven years old"
    let from = if word == "old"
        && matches!(
            page.lower(sentence.words[before]).as_ref(),
            "years" | "year"
        ) {
        i.checked_sub(2)?
    } else {
        i
    };
    Some(CharacterTrait {
        character: person.id.clone(),
        kind,
        value: [sentence.words[from][0], sentence.words[i][1]],
        spoken: sentence.spoken,
    })
}

fn possession(page: &Page, sentence: &Sentence, i: usize, word: &str) -> Option<Possession> {
    let kind = POSSESSION.iter().find(|(verb, _)| *verb == word)?.1;
    let person = page.distant_subject(sentence, i)?;
    let mut first = i + 1;
    while matches!(
        page.lower(*sentence.words.get(first)?).as_ref(),
        "up" | "out" | "off" | "away"
    ) {
        first += 1;
    }
    if !DETERMINERS.contains(&page.lower(sentence.words[first]).as_ref()) {
        return None;
    }
    let noun = (first + 1..sentence.words.len().min(first + 5))
        .find(|&j| OBJECTS.contains(&page.lower(sentence.words[j]).as_ref()))?;
    // "the horse's head", "a letter-box": the thing itself must end the phrase.
    let thing = [sentence.words[first][0], sentence.words[noun][1]];
    if page.at(thing).contains([',', '—', ':']) {
        return None;
    }
    let source = sentence
        .words
        .get(noun + 1)
        .filter(|&&w| page.lower(w) == "from");
    let other = source
        .and_then(|_| page.object(sentence, noun))
        .filter(|other| other.id != person.id)
        .map(|other| other.id.clone());
    let own = Some(person.id.clone());
    let (from, to) = match kind {
        PossessionKind::Loses | PossessionKind::Sells => (own, None),
        _ => (other, own),
    };
    Some(Possession {
        thing,
        kind,
        from,
        to,
        trigger: sentence.words[i],
    })
}

/// Only what the text itself calls untrue.
fn untruths(page: &Page) -> Vec<Untruth> {
    let mut found = Vec::new();
    for line in &page.document.dialogue.lines {
        let (Some(speaker), Some(tag)) = (&line.speaker, line.tag_span) else {
            continue;
        };
        let cue = super::page::words(page.text, tag).find_map(|span| {
            let kind = match page.lower(span).as_ref() {
                "lied" | "fibbed" => UntruthKind::Lie,
                "joked" | "jested" => UntruthKind::Joke,
                _ => return None,
            };
            Some((kind, span))
        });
        if let Some((kind, cue)) = cue {
            found.push(Untruth {
                character: speaker.clone(),
                kind,
                cue,
                content: line.span,
            });
        }
    }
    for sentence in page.paragraphs.iter().flat_map(|p| &p.sentences) {
        if sentence.spoken {
            continue;
        }
        for i in 0..sentence.words.len() {
            if page.lower(sentence.words[i]) != "pretended" {
                continue;
            }
            let cue = ["pretended to be", "pretended that", "pretended to"]
                .iter()
                .find_map(|phrase| page.reads(sentence, i, phrase));
            let Some(cue) = cue else {
                continue;
            };
            let next = sentence.words.iter().position(|w| w[0] >= cue[1]);
            let content = next.and_then(|next| page.rest(sentence, next));
            if let (Some(person), Some(content)) = (page.subject(sentence, i), content) {
                found.push(Untruth {
                    character: person.id.clone(),
                    kind: UntruthKind::Pretence,
                    cue,
                    content,
                });
            }
        }
    }
    found.sort_by_key(|u: &Untruth| u.cue);
    found
}
