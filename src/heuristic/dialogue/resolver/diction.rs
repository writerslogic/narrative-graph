//! How much the words of a line are like the words each person uses elsewhere in the text.

use super::Identity;
use std::collections::HashMap;

/// Evidence for one possible speaker.
pub(in crate::heuristic) const DICTION: usize = 7;

/// A line this likely to be someone's shows how they speak.
const LEARNED: f32 = 0.5;
/// How many words of a person it takes to weigh as much as the speech of the whole text.
const PRIOR: f32 = 20.0;
/// One word says no more than this for or against a person.
const SAYS: std::ops::RangeInclusive<f32> = -1.0..=1.5;

/// The words, or the word pairs, of every line.
struct Table {
    /// The distinct words of each line with how often each occurs in it.
    lines: Vec<Vec<(usize, f32)>>,
    /// How many words each line has.
    lengths: Vec<f32>,
    /// The share of each word in all the speech of the text.
    shares: Vec<f32>,
}

impl Table {
    fn new(lines: &[Vec<usize>], distinct: usize) -> Self {
        let mut counts = vec![0.0f32; distinct];
        let lengths: Vec<_> = lines.iter().map(|line| line.len() as f32).collect();
        let lines = lines
            .iter()
            .map(|line| {
                let mut words = line.clone();
                words.sort_unstable();
                let line: Vec<_> = words
                    .chunk_by(|a, b| a == b)
                    .map(|same| (same[0], same.len() as f32))
                    .collect();
                for &(word, times) in &line {
                    counts[word] += times;
                }
                line
            })
            .collect();
        let all = lengths.iter().sum::<f32>() + 1.0 + 0.5 * (distinct + 1) as f32;
        let shares = counts.into_iter().map(|n| (n + 0.5) / all).collect();
        Self {
            lines,
            lengths,
            shares,
        }
    }
}

/// The words each person is thought to have said.
struct Usage {
    /// Who says each word and how often, in the order of their identities.
    speakers: Vec<Vec<(Identity, f32)>>,
    /// How many words each person says.
    totals: HashMap<Identity, f32>,
}

impl Usage {
    fn new(table: &Table, owners: &[Option<(Identity, f32)>]) -> Self {
        let mut speakers = vec![Vec::<(Identity, f32)>::new(); table.shares.len()];
        let mut totals = HashMap::new();
        for ((line, length), owner) in table.lines.iter().zip(&table.lengths).zip(owners) {
            let Some((id, chance)) = *owner else { continue };
            *totals.entry(id).or_default() += chance * length;
            for &(word, times) in line {
                let speakers = &mut speakers[word];
                match speakers.binary_search_by_key(&id, |s| s.0) {
                    Ok(at) => speakers[at].1 += chance * times,
                    Err(at) => speakers.insert(at, (id, chance * times)),
                }
            }
        }
        Self { speakers, totals }
    }

    /// How much more usual the words of line `i` are for a person than for the text, and how many
    /// other words of theirs are known.
    fn likeness(
        &self,
        table: &Table,
        i: usize,
        id: Identity,
        owner: Option<(Identity, f32)>,
    ) -> (f32, f32) {
        let own = owner.filter(|o| o.0 == id).map_or(0.0, |o| o.1);
        let known = self.totals.get(&id).copied().unwrap_or(0.0) - own * table.lengths[i];
        if known <= 0.5 {
            return (0.0, 0.0);
        }
        let sum = table.lines[i]
            .iter()
            .map(|&(word, times)| {
                let speakers = &self.speakers[word];
                let said = speakers
                    .binary_search_by_key(&id, |s| s.0)
                    .map_or(0.0, |at| speakers[at].1 - own * times)
                    .max(0.0);
                let share = table.shares[word];
                let usual = (said + PRIOR * share) / (known + PRIOR) / share;
                times * usual.ln().clamp(*SAYS.start(), *SAYS.end())
            })
            .sum();
        (sum, known)
    }
}

/// The words of every line of a text.
pub(super) struct Diction {
    words: Table,
    pairs: Table,
}

impl Diction {
    pub(super) fn new<'a>(lines: impl Iterator<Item = Vec<&'a str>>) -> Self {
        let mut ids: HashMap<String, usize> = HashMap::new();
        let mut pair_ids: HashMap<[Option<usize>; 2], usize> = HashMap::new();
        let (mut words, mut pairs) = (Vec::new(), Vec::new());
        for pieces in lines {
            let line: Vec<usize> = pieces
                .into_iter()
                .flat_map(split)
                .map(|word| {
                    let next = ids.len();
                    *ids.entry(word.to_lowercase().replace('’', "'"))
                        .or_insert(next)
                })
                .collect();
            let ends = std::iter::once(None)
                .chain(line.iter().copied().map(Some))
                .zip(line.iter().copied().map(Some).chain([None]));
            pairs.push(
                ends.map(|(a, b)| {
                    let next = pair_ids.len();
                    *pair_ids.entry([a, b]).or_insert(next)
                })
                .collect::<Vec<_>>(),
            );
            words.push(line);
        }
        Self {
            words: Table::new(&words, ids.len()),
            pairs: Table::new(&pairs, pair_ids.len()),
        }
    }

    /// What everyone is thought to say, given the chance of each possible speaker of each line.
    pub(super) fn learn<'a>(
        &'a self,
        possible: impl Iterator<Item = Vec<(Identity, f32)>>,
    ) -> Habits<'a> {
        let owners: Vec<_> = possible
            .map(|row| {
                row.into_iter()
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .filter(|&(_, chance)| chance >= LEARNED)
            })
            .collect();
        Habits {
            words: Usage::new(&self.words, &owners),
            pairs: Usage::new(&self.pairs, &owners),
            diction: self,
            owners,
        }
    }
}

/// How everyone in the text is thought to speak.
pub(super) struct Habits<'a> {
    diction: &'a Diction,
    owners: Vec<Option<(Identity, f32)>>,
    words: Usage,
    pairs: Usage,
}

impl Habits<'_> {
    /// How much line `i` sounds like each of `people`, leaving out what the line itself taught.
    pub(super) fn weigh(&self, i: usize, people: &[Identity]) -> Vec<[f32; DICTION]> {
        let mut out = vec![[0.0; DICTION]; people.len()];
        let owner = self.owners[i];
        let tables = [
            (&self.words, &self.diction.words),
            (&self.pairs, &self.diction.pairs),
        ];
        for (at, (usage, table)) in tables.into_iter().enumerate() {
            for (row, &id) in out.iter_mut().zip(people) {
                let (sum, known) = usage.likeness(table, i, id, owner);
                row[3 * at] = sum;
                row[3 * at + 1] = sum / table.lengths[i].max(1.0);
                if at == 0 {
                    row[DICTION - 1] = known.ln_1p();
                }
            }
            for row in 0..out.len() {
                let rival = (0..out.len())
                    .filter(|&other| other != row)
                    .map(|other| out[other][3 * at])
                    .reduce(f32::max);
                out[row][3 * at + 2] = out[row][3 * at] - rival.unwrap_or(0.0);
            }
        }
        out
    }
}

/// The words of a line, and the marks that show its tone.
fn split(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let start = rest.find(|c: char| c.is_alphabetic() || matches!(c, '!' | '?' | '—' | '…'))?;
        rest = &rest[start..];
        let mut end = rest.chars().next()?.len_utf8();
        if rest.starts_with(char::is_alphabetic) {
            loop {
                end += rest[end..]
                    .find(|c: char| !c.is_alphabetic())
                    .unwrap_or(rest.len() - end);
                let mut after = rest[end..].chars();
                match (after.next(), after.next()) {
                    (Some(mark @ ('\'' | '’')), Some(next)) if next.is_alphabetic() => {
                        end += mark.len_utf8();
                    }
                    _ => break,
                }
            }
        }
        let (word, after) = rest.split_at(end);
        rest = after;
        Some(word)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_split_into_words_and_marks_of_tone() {
        assert_eq!(
            split("Don’t go, 'Lizer—it's là-bas! 42 boys' hats").collect::<Vec<_>>(),
            ["Don’t", "go", "Lizer", "—", "it's", "là", "bas", "!", "boys", "hats"]
        );
        assert_eq!(split(" 12, '' ").count(), 0);
    }

    #[test]
    fn a_line_sounds_like_the_person_who_talks_that_way_and_not_like_itself() {
        let said = [
            "Aye, lass, thou knowest nowt",
            "I am, my dear sir, your servant",
            "Aye, thou art a good lass",
            "My dear sir, I am quite well",
        ];
        let diction = Diction::new(said.iter().map(|line| vec![*line]));
        let sure = |id| vec![(id, 1.0), (1 - id, 0.0)];
        let open = || vec![(0, 0.4), (1, 0.4)];
        let known = [sure(0), sure(1), open(), open()];
        let habits = diction.learn(known.into_iter());
        for (line, speaker) in [(2, 0), (3, 1)] {
            let rows = habits.weigh(line, &[0, 1]);
            for clue in [0, 1, 2, 3] {
                assert!(rows[speaker][clue] > rows[1 - speaker][clue]);
            }
            assert_eq!(rows[0][2], -rows[1][2]);
        }
        // Nothing else of the first speaker is known once the line itself is left out.
        assert_eq!(habits.weigh(0, &[0])[0], [0.0; DICTION]);
        assert_eq!(habits.weigh(2, &[7])[0], [0.0; DICTION]);
    }
}
