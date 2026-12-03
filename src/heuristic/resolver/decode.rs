use super::speech::{Candidate, Turn};
use super::{Identity, Resolution};

pub(super) fn speakers(turns: &[Turn], mode: Resolution) -> Vec<Option<Identity>> {
    let mut chosen = Vec::with_capacity(turns.len());
    let mut left = 0;
    for right in (1..turns.len())
        .filter(|&i| turns[i].starts_exchange)
        .chain(std::iter::once(turns.len()))
    {
        let span = &turns[left..right];
        match mode {
            Resolution::Contextual => decode(span, &mut chosen),
            Resolution::Tracker => track(span, &mut chosen),
            Resolution::Local | Resolution::Legacy => {
                chosen.extend(span.iter().map(|turn| {
                    turn.choices
                        .iter()
                        .max_by(|a, b| a.score.total_cmp(&b.score))
                        .and_then(|choice| choice.id)
                }));
            }
        }
        left = right;
    }
    chosen
}

fn transition(
    turn: &Turn,
    previous: &Turn,
    before: Option<Identity>,
    prior: Option<Identity>,
    next: Option<Identity>,
) -> f32 {
    let (Some(prior), Some(next)) = (prior, next) else {
        return 0.0;
    };
    if prior == next {
        if turn.report.is_some_and(|report| report.resume) {
            return 1.75;
        }
        return if turn.new_paragraph {
            if turn.responds {
                -1.18
            } else {
                -0.72
            }
        } else {
            turn.continuity
        };
    }
    let reply = if previous.listener == Some(next) {
        0.78 * previous.listener_weight
    } else {
        0.0
    };
    let address = if turn.listener == Some(prior) {
        0.38 * turn.listener_weight
    } else {
        0.0
    };
    let repeated_pair = if before == Some(next) && turn.new_paragraph {
        0.55
    } else {
        0.0
    };
    reply + address + repeated_pair
}

#[derive(Clone, Copy)]
struct Step {
    score: f32,
    parent: usize,
}

fn decode(turns: &[Turn], chosen: &mut Vec<Option<Identity>>) {
    let Some((first, remaining)) = turns.split_first() else {
        return;
    };
    let mut layers = Vec::with_capacity(turns.len());
    layers.push(
        first
            .choices
            .iter()
            .map(|c| Step {
                score: c.score,
                parent: 0,
            })
            .collect::<Vec<_>>(),
    );
    for (i, turn) in remaining.iter().enumerate() {
        let prior = &turns[i];
        let before = i.checked_sub(1).map(|j| &turns[j].choices[..]);
        let older_count = before.map_or(1, <[Candidate]>::len);
        let layer = &layers[i];
        let last_count = prior.choices.len();
        let mut next = Vec::with_capacity(last_count * turn.choices.len());
        for (last, previous) in prior.choices.iter().enumerate() {
            for current in &turn.choices {
                let mut best = Step {
                    score: f32::NEG_INFINITY,
                    parent: 0,
                };
                for older in 0..older_count {
                    let pos = older * last_count + last;
                    let prev_id = before.and_then(|choices| choices[older].id);
                    let value = layer[pos].score
                        + transition(turn, prior, prev_id, previous.id, current.id);
                    if value > best.score {
                        best = Step {
                            score: value,
                            parent: pos,
                        };
                    }
                }
                best.score += current.score;
                next.push(best);
            }
        }
        layers.push(next);
    }
    let end = chosen.len();
    let mut at = best_step(layers.last().into_iter().flatten().map(|step| step.score));
    for (turn, layer) in turns.iter().zip(layers.iter()).rev() {
        chosen.push(turn.choices[at % turn.choices.len()].id);
        at = layer[at].parent;
    }
    chosen[end..].reverse();
}

fn best_step(values: impl Iterator<Item = f32>) -> usize {
    values
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)))
        .map_or(0, |(index, _)| index)
}

const BEAM_WIDTH: usize = 12;
const ACTIVE: usize = 4;

#[derive(Clone, Copy, Default)]
struct Hypothesis {
    score: f32,
    parent: usize,
    speaker: Option<Identity>,
    before: Option<Identity>,
    participants: [Option<Identity>; ACTIVE],
}

fn track(turns: &[Turn], chosen: &mut Vec<Option<Identity>>) {
    let initial = [Hypothesis::default()];
    let mut layers: Vec<Vec<Hypothesis>> = Vec::with_capacity(turns.len());
    let mut pending = Vec::with_capacity(BEAM_WIDTH * super::speech::MAX_CANDIDATES);
    for (i, turn) in turns.iter().enumerate() {
        let previous = i.checked_sub(1).map(|j| &turns[j]);
        let history = layers.last().map_or(initial.as_slice(), Vec::as_slice);
        pending.clear();
        for (parent, state) in history.iter().enumerate() {
            for &Candidate { id, score, .. } in &turn.choices {
                let mut participants = state.participants;
                let mut update = score;
                if let Some(previous) = previous {
                    update += transition(turn, previous, state.before, state.speaker, id) * 0.75;
                }
                if let Some(speaker) = id {
                    let last = participants.iter().position(|&p| p == Some(speaker));
                    if let Some(rank) = last {
                        update += 0.52 - 0.11 * rank as f32;
                    } else if participants[1].is_some() && turn.choices.len() != 1 {
                        update -= 0.47;
                    }
                    let rank = last.unwrap_or(ACTIVE - 1);
                    participants[..=rank].rotate_right(1);
                    participants[0] = id;
                }
                pending.push(Hypothesis {
                    score: state.score + update,
                    parent,
                    speaker: id,
                    before: state.speaker,
                    participants,
                });
            }
        }
        pending.sort_unstable_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(a.parent.cmp(&b.parent))
                .then(a.speaker.cmp(&b.speaker))
        });
        let mut survivors = Vec::with_capacity(BEAM_WIDTH);
        for hypothesis in pending.iter().copied() {
            if survivors.iter().any(|s: &Hypothesis| {
                s.speaker == hypothesis.speaker
                    && s.before == hypothesis.before
                    && s.participants == hypothesis.participants
            }) {
                continue;
            }
            survivors.push(hypothesis);
            if survivors.len() == BEAM_WIDTH {
                break;
            }
        }
        layers.push(survivors);
    }
    let end = chosen.len();
    let mut index = 0;
    for hypotheses in layers.iter().rev() {
        let best = hypotheses[index];
        chosen.push(best.speaker);
        index = best.parent;
    }
    chosen[end..].reverse();
}
