//! The people of Graph's reading and the people of the windows, who can go by other ids: "the
//! girl" is "girl" in a window.

use crate::heuristic::Rereading;
use crate::joint::scene::Scene;
use crate::{DialogueLine, DocumentAnalysis, MentionKind};
use std::collections::{BTreeMap, BTreeSet};

/// The chance of a speaker Graph names without having measured one.
const UNMEASURED: f32 = 0.35;

type Votes<'a> = BTreeMap<&'a str, Vec<(&'a str, usize)>>;

pub(super) struct People<'a> {
    graph: &'a DocumentAnalysis,
    prepared: &'a DocumentAnalysis,
    weighed: &'a [Rereading],
    ids: BTreeSet<&'a str>,
    /// Each of Graph's people as the windows know them, by the places both are named at.
    listed: BTreeMap<&'a str, &'a str>,
    /// Each person of the windows as Graph knows them.
    known: BTreeMap<&'a str, &'a str>,
}

/// The first of those with the most votes.
fn most<'a>(votes: &[(&'a str, usize)]) -> Option<(&'a str, usize)> {
    votes.iter().copied().fold(None, |best, next| match best {
        Some((_, count)) if count >= next.1 => best,
        _ => Some(next),
    })
}

fn vote<'a>(votes: &mut Votes<'a>, of: &'a str, to: &'a str, count: usize) {
    let votes = votes.entry(of).or_default();
    match votes.iter_mut().find(|(id, _)| *id == to) {
        Some((_, sum)) => *sum += count,
        None => votes.push((to, count)),
    }
}

fn overlap(span: [usize; 2], line: &DialogueLine) -> usize {
    line.spoken_spans
        .iter()
        .map(|spoken| {
            span[1]
                .min(spoken[1])
                .saturating_sub(span[0].max(spoken[0]))
        })
        .sum()
}

impl<'a> People<'a> {
    /// `graph` is Graph's reading with its chances in `weighed`, and `prepared` the same reading
    /// after the windows were cut from it.
    pub fn new(
        graph: &'a DocumentAnalysis,
        prepared: &'a DocumentAnalysis,
        weighed: &'a [Rereading],
    ) -> Self {
        let named = |document: &'a DocumentAnalysis| {
            document
                .mentions
                .iter()
                .filter(|mention| mention.kind != MentionKind::Pronoun)
        };
        let at: BTreeMap<_, _> = named(prepared)
            .map(|mention| (mention.span, mention.id.as_str()))
            .collect();
        let mut votes = Votes::new();
        for mention in named(graph) {
            if let Some(id) = at.get(&mention.span) {
                vote(&mut votes, &mention.id, id, 1);
            }
        }
        let mut back = Votes::new();
        let mut listed = BTreeMap::new();
        for (id, votes) in &votes {
            if let Some((other, count)) = most(votes) {
                listed.insert(*id, other);
                vote(&mut back, other, id, count);
            }
        }
        Self {
            graph,
            prepared,
            weighed,
            ids: graph.characters.iter().map(|c| c.id.as_str()).collect(),
            listed,
            known: back
                .iter()
                .filter_map(|(id, votes)| Some((*id, most(votes)?.0)))
                .collect(),
        }
    }

    /// The line a window calls `turn`.
    pub fn line(&self, turn: usize) -> Option<&'a DialogueLine> {
        self.prepared.dialogue.lines.get(turn)
    }

    /// Graph's id for a person of the windows.
    pub fn known(&self, id: &str) -> Option<&'a str> {
        let article = || self.ids.get(format!("the {id}").as_str());
        self.ids
            .get(id)
            .or_else(|| self.known.get(id))
            .or_else(article)
            .copied()
    }

    /// Graph's chances for the people a window lists, one row for each of its quotations. Graph's
    /// answer counts with its own confidence where it is not the likeliest person.
    pub fn chances(&self, window: &Scene) -> Vec<Vec<f64>> {
        let slot = |id: &str| {
            let at = |id: &str| window.roster.iter().position(|person| person == id);
            at(id)
                .or_else(|| at(self.listed.get(id)?))
                .or_else(|| at(id.strip_prefix("the ")?))
        };
        window
            .turns
            .iter()
            .map(|&turn| {
                let mut chances = vec![0.0; window.roster.len()];
                let Some(line) = self.line(turn) else {
                    return chances;
                };
                let mut order = Vec::new();
                for (id, _, chance) in self.weighing(line).map_or(&[][..], |w| &w.possible) {
                    if let Some(slot) = slot(id) {
                        if !order.contains(&slot) {
                            order.push(slot);
                        }
                        chances[slot] += f64::from(*chance);
                    }
                }
                if let Some((slot, confidence)) = self.answer(line, slot) {
                    let likeliest =
                        super::likeliest(order.iter().map(|&slot| (slot, chances[slot])));
                    if likeliest.map(|(likeliest, _)| likeliest) != Some(slot) {
                        chances[slot] = chances[slot].max(confidence);
                        let rest = chances.iter().sum::<f64>() - chances[slot];
                        let left = if rest > 0.0 {
                            ((1.0 - chances[slot]) / rest).min(1.0)
                        } else {
                            1.0
                        };
                        for (at, chance) in chances.iter_mut().enumerate() {
                            if at != slot {
                                *chance *= left;
                            }
                        }
                    }
                }
                for chance in &mut chances {
                    *chance = chance.min(1.0);
                }
                chances
            })
            .collect()
    }

    /// Graph's weighing of the line, or of the surest one it shares words with.
    fn weighing(&self, line: &DialogueLine) -> Option<&'a Rereading> {
        let surest = |found: &mut dyn Iterator<Item = &'a Rereading>| {
            super::likeliest(found.map(|weighed| {
                let chances = weighed.possible.iter().map(|(.., chance)| *chance);
                (weighed, f64::from(chances.fold(0.0, f32::max)))
            }))
            .map(|(weighed, _)| weighed)
        };
        surest(&mut self.weighed.iter().filter(|w| w.span == line.span))
            .or_else(|| surest(&mut self.weighed.iter().filter(|w| overlap(w.span, line) > 0)))
    }

    /// The place of Graph's own speaker among the listed people, with its confidence.
    fn answer(
        &self,
        line: &DialogueLine,
        slot: impl Fn(&str) -> Option<usize>,
    ) -> Option<(usize, f64)> {
        let own = self.graph.dialogue.lines.iter();
        let (own, shared) = super::likeliest(own.map(|own| (own, overlap(own.span, line) as f64)))?;
        let speaker = own.speaker.as_deref().filter(|_| shared > 0.0)?;
        let confidence = own.confidence.filter(|&c| c > 0.0).unwrap_or(UNMEASURED);
        Some((slot(speaker)?, f64::from(confidence)))
    }
}
