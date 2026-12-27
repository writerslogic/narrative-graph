//! Whom the narration is following: the names it gives, and the `he` and `she` that carry them on.

use super::{Identity, Occurrence};
use crate::heuristic::pack::{among, lists};
use crate::text::paragraph_break;
use crate::{DialogueLine, Gender};

/// Evidence for one possible speaker.
pub(super) const FOCUS: usize = 13;

/// How far back the narration counts, in bytes.
const REACH: usize = 4_000;
/// The stretch in which mentions are counted against each other.
const NEAR: usize = 1_500;
/// How far past the line's paragraph the next mention counts.
const AHEAD: usize = 600;
/// Someone not mentioned for this long gives way to a name that is no subject.
const FADES: usize = 1_500;
/// The place of someone the narration does not mention.
const ABSENT: f32 = 9.0;

/// Words that may stand before the subject of a sentence or clause.
const LEADS: [&str; 34] = [
    "again",
    "although",
    "and",
    "as",
    "because",
    "but",
    "here",
    "how",
    "if",
    "meanwhile",
    "nor",
    "now",
    "once",
    "only",
    "or",
    "perhaps",
    "since",
    "so",
    "still",
    "that",
    "then",
    "there",
    "though",
    "thus",
    "till",
    "unless",
    "until",
    "what",
    "when",
    "whenever",
    "where",
    "while",
    "why",
    "yet",
];
/// Words that belong to the name after them.
const WITH_NAMES: [&str; 14] = [
    "the", "mr", "mrs", "ms", "dr", "miss", "sir", "lady", "lord", "old", "young", "little",
    "poor", "dear",
];

/// One mention of a person in the narration.
struct Mention {
    at: usize,
    id: Identity,
    /// Whether the person is the one who acts, as in `Harry rose` but not in `she saw Harry`.
    acts: bool,
    named: bool,
}

/// The mentions of people in the narration of a text, in order.
pub(super) struct Focus {
    mentions: Vec<Mention>,
}

/// The place in the text where a line stands.
pub(super) struct Place {
    pub span: [usize; 2],
    pub paragraph: [usize; 2],
    /// Where the line before it ends.
    pub after: usize,
    /// The sex its speech tag shows, 1 for a man, -1 for a woman.
    pub said: i8,
    pub clause: [usize; 2],
}

/// The last people of each sex to act.
#[derive(Default)]
struct Followed {
    man: Option<(usize, Identity)>,
    woman: Option<(usize, Identity)>,
    /// The last one whose sex the text does not show.
    either: Option<(usize, Identity)>,
}

impl Followed {
    fn slot(&mut self, sex: Option<Gender>) -> &mut Option<(usize, Identity)> {
        match sex {
            Some(Gender::Masculine) => &mut self.man,
            Some(Gender::Feminine) => &mut self.woman,
            _ => &mut self.either,
        }
    }

    fn name(&mut self, at: usize, id: Identity, sex: Option<Gender>, acts: bool) {
        let slot = self.slot(sex);
        if acts || slot.map_or(true, |(last, held)| held == id || at - last > FADES) {
            *slot = Some((at, id));
        }
    }

    fn pronoun(&mut self, at: usize, sex: Gender) -> Option<Identity> {
        let known = *self.slot(Some(sex));
        let latest = known.max(self.either);
        let (_, id) = latest?;
        let slot = if latest == known {
            self.slot(Some(sex))
        } else {
            &mut self.either
        };
        *slot = Some((at, id));
        Some(id)
    }
}

/// Whether the name that starts at `at` can be the subject of its clause.
fn may_act(text: &str, [start, end]: [usize; 2], speech_verbs: &[&str]) -> bool {
    if text[end..].starts_with("’s ") || text[end..].starts_with("'s ") {
        return false;
    }
    let mut head = &text[..start];
    loop {
        let trimmed = head.trim_end();
        if trimmed.is_empty() || paragraph_break(&head[trimmed.len()..]) {
            return true;
        }
        let bare = trimmed.strip_suffix('.').unwrap_or(trimmed);
        let word = &bare[bare
            .char_indices()
            .rev()
            .find(|&(_, c)| !c.is_alphabetic())
            .map_or(0, |(i, c)| i + c.len_utf8())..];
        if among(&WITH_NAMES, word) {
            head = &bare[..bare.len() - word.len()];
            continue;
        }
        if bare.len() < trimmed.len() || word.is_empty() {
            return true;
        }
        // `“No,” said Harry` and `“No,” Harry said` both show who acts.
        let before = bare[..bare.len() - word.len()].trim_end();
        return among(&LEADS, word)
            || word.len() > 4 && word.ends_with("ly")
            || lists(speech_verbs, word) && before.ends_with(['”', '"', '’', '\'']);
    }
}

impl Focus {
    pub(super) fn read(
        text: &str,
        lines: &[DialogueLine],
        names: &[Occurrence],
        narrator: Option<Identity>,
        speech_verbs: &[&str],
        sex: impl Fn(Identity) -> Option<Gender>,
    ) -> Self {
        let mut spoken: Vec<[usize; 2]> = lines
            .iter()
            .flat_map(|line| line.spoken_spans.iter().copied())
            .collect();
        spoken.sort_unstable();
        spoken.push([text.len(); 2]);
        let mut mentions = Vec::new();
        let mut followed = Followed::default();
        let mut names = names.iter().filter(|m| m.direct && !m.quoted).peekable();
        let mut at = 0;
        for [start, end] in spoken {
            while at < start {
                while names.next_if(|m| m.span[0] < at).is_some() {}
                let word = text[at..start]
                    .find(|c: char| c.is_alphabetic())
                    .map_or(start, |skip| at + skip);
                let Some(name) = names.next_if(|m| m.span[0] <= word && m.span[0] < start) else {
                    let stop = text[word..start]
                        .find(|c: char| !c.is_alphabetic())
                        .map_or(start, |length| word + length);
                    let (sex, acts) = match &text[word..stop] {
                        "he" | "He" => (Some(Gender::Masculine), true),
                        "him" | "his" | "His" | "himself" => (Some(Gender::Masculine), false),
                        "she" | "She" => (Some(Gender::Feminine), true),
                        "her" | "Her" | "hers" | "herself" => (Some(Gender::Feminine), false),
                        "I" => (None, true),
                        "me" | "my" | "My" | "myself" => (None, false),
                        _ => {
                            at = stop.max(at + 1);
                            continue;
                        }
                    };
                    let id = match sex {
                        Some(sex) => followed.pronoun(word, sex),
                        None => narrator,
                    };
                    mentions.extend(id.map(|id| Mention {
                        at: word,
                        id,
                        acts,
                        named: false,
                    }));
                    at = stop;
                    continue;
                };
                let acts = may_act(text, name.span, speech_verbs);
                followed.name(name.span[0], name.id, sex(name.id), acts);
                mentions.push(Mention {
                    at: name.span[0],
                    id: name.id,
                    acts,
                    named: true,
                });
                at = name.span[1].max(at + 1);
            }
            at = at.max(end);
        }
        Self { mentions }
    }

    fn within(&self, [start, end]: [usize; 2]) -> &[Mention] {
        let from = self.mentions.partition_point(|m| m.at < start);
        let to = self.mentions.partition_point(|m| m.at < end);
        &self.mentions[from..to.max(from)]
    }

    /// The evidence for each of `people` at one line.
    pub(super) fn weigh(
        &self,
        place: &Place,
        people: &[Identity],
        sex: impl Fn(Identity) -> Option<Gender>,
    ) -> Vec<[f32; FOCUS]> {
        let start = place.span[0];
        let before = self.within([start.saturating_sub(REACH), start]);
        let all = latest(before.iter());
        let said = match place.said {
            0 => None,
            1.. => Some(Gender::Masculine),
            _ => Some(Gender::Feminine),
        };
        let fits = |id: Identity, wanted: Option<Gender>| {
            wanted.map_or(true, |wanted| sex(id).map_or(true, |own| own == wanted))
        };
        let acting = latest(before.iter().filter(|m| m.acts && fits(m.id, said)));
        let near = self.within([start.saturating_sub(NEAR), start]);
        let gap = self.within([place.after.max(start.saturating_sub(REACH)), start]);
        let beside: Vec<&Mention> = self
            .within([place.paragraph[0], start])
            .iter()
            .chain(self.within([start, place.paragraph[1]]))
            .collect();
        let tag = self.within(place.clause).first().map(|m| m.id);
        let next = self
            .within([place.paragraph[1], place.paragraph[1] + AHEAD])
            .iter()
            .find(|m| m.acts)
            .map(|m| m.id);
        let far = |m: Option<&Mention>| (m.map_or(2 * REACH, |m| start - m.at) as f32).ln_1p();
        let flag = |value: bool| f32::from(u8::from(value));
        people
            .iter()
            .map(|&id| {
                let own = sex(id);
                let last = before.iter().rev().find(|m| m.id == id);
                let times = near.iter().filter(|m| m.id == id).count() as f32;
                [
                    rank(all.iter().copied(), id),
                    rank(all.iter().copied().filter(|&other| fits(other, own)), id),
                    far(last),
                    far(before.iter().rev().find(|m| m.id == id && m.named)),
                    rank(acting.iter().copied(), id),
                    flag(tag == Some(id)),
                    times,
                    times / near.len().max(1) as f32,
                    flag(last.is_some_and(|m| m.acts)),
                    flag(next == Some(id)),
                    beside.iter().filter(|m| m.id == id && m.acts).count() as f32,
                    flag(beside.first().map(|m| m.id) == Some(id)),
                    flag(gap.iter().rev().find(|m| m.acts).map(|m| m.id) == Some(id)),
                ]
            })
            .collect()
    }
}

fn latest<'a>(mentions: impl DoubleEndedIterator<Item = &'a Mention>) -> Vec<Identity> {
    let mut found = Vec::new();
    for m in mentions.rev() {
        if !found.contains(&m.id) {
            found.push(m.id);
        }
    }
    found
}

fn rank(mut row: impl Iterator<Item = Identity>, id: Identity) -> f32 {
    row.position(|other| other == id)
        .map_or(ABSENT, |at| at.min(8) as f32)
}
