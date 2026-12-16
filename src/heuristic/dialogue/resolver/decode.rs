use super::speech::{Candidate, Turn};
use super::{Identity, QuoteMerging, Resolution};
use crate::Result;

pub(super) fn speakers(
    turns: &[Turn],
    mode: Resolution,
    merging: QuoteMerging,
    earlier: bool,
    threads: usize,
) -> Result<Vec<Option<Identity>>> {
    let mut exchanges = Vec::new();
    let mut left = 0;
    for right in (1..turns.len())
        .filter(|&i| turns[i].starts_exchange)
        .chain(std::iter::once(turns.len()))
    {
        exchanges.push(&turns[left..right]);
        left = right;
    }
    let chosen = crate::parallel::ranges(exchanges.len(), threads, |range| {
        let mut chosen = Vec::new();
        for span in &exchanges[range] {
            exchange(span, mode, merging, earlier, &mut chosen);
        }
        Ok(chosen)
    })?;
    Ok(chosen.concat())
}

fn exchange(
    span: &[Turn],
    mode: Resolution,
    merging: QuoteMerging,
    earlier: bool,
    chosen: &mut Vec<Option<Identity>>,
) {
    if span.iter().all(|turn| turn.choices.len() == 1) {
        chosen.extend(span.iter().map(|turn| turn.choices[0].id));
        return;
    }
    match mode {
        Resolution::Contextual => decode(span, chosen, earlier),
        Resolution::Tracker => track(
            span,
            chosen,
            earlier,
            merging == QuoteMerging::Reconstructed,
        ),
        Resolution::Local | Resolution::Legacy => {
            chosen.extend(span.iter().map(|turn| {
                turn.choices
                    .iter()
                    .max_by(|a, b| a.score.total_cmp(&b.score))
                    .and_then(|choice| choice.id)
            }));
        }
    }
}

fn transition(
    turn: &Turn,
    previous: &Turn,
    before: Option<Identity>,
    prior: Option<Identity>,
    next: Option<Identity>,
    turn_weight: f32,
) -> f32 {
    let (Some(prior), Some(next)) = (prior, next) else {
        return 0.0;
    };
    if prior == next {
        let continuity = if turn.report.is_some_and(|report| report.resume) {
            1.75
        } else if !turn.new_paragraph {
            turn.continuity
        } else if turn.responds {
            -1.18
        } else {
            -0.72
        };
        return turn_weight * continuity;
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
    reply + address + turn_weight * repeated_pair
}

#[derive(Clone, Copy)]
struct Step {
    score: f32,
    parent: usize,
}

fn decode(turns: &[Turn], chosen: &mut Vec<Option<Identity>>, earlier: bool) {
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
    if earlier {
        chosen.push(first.choices[best_step(first.choices.iter().map(|c| c.score))].id);
    }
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
                        + transition(turn, prior, prev_id, previous.id, current.id, 1.0);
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
        if earlier {
            let at = best_step(next.iter().map(|step| step.score));
            chosen.push(turn.choices[at % turn.choices.len()].id);
        }
        layers.push(next);
    }
    if earlier {
        return;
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

fn track(turns: &[Turn], chosen: &mut Vec<Option<Identity>>, earlier: bool, reconstructed: bool) {
    let participant_weight = if reconstructed { 2.0 } else { 1.0 };
    let initial = [Hypothesis::default()];
    let mut layers: Vec<Vec<Hypothesis>> = Vec::with_capacity(turns.len());
    let mut pending = Vec::with_capacity(BEAM_WIDTH * super::speech::MAX_CANDIDATES);
    for (i, turn) in turns.iter().enumerate() {
        let abstention_score = if reconstructed && turn.choices.len() > 1 {
            0.5
        } else {
            0.0
        };
        let previous = i.checked_sub(1).map(|j| &turns[j]);
        let history = layers.last().map_or(initial.as_slice(), Vec::as_slice);
        pending.clear();
        for (parent, state) in history.iter().enumerate() {
            for &Candidate { id, score, .. } in &turn.choices {
                let mut participants = state.participants;
                let mut update = if id.is_none() {
                    score + abstention_score
                } else {
                    score
                };
                if let Some(previous) = previous {
                    update += 0.75
                        * transition(
                            turn,
                            previous,
                            state.before,
                            state.speaker,
                            id,
                            participant_weight,
                        );
                }
                if let Some(speaker) = id {
                    let last = participants.iter().position(|&p| p == Some(speaker));
                    if let Some(rank) = last {
                        update += participant_weight * (0.52 - 0.11 * rank as f32);
                    } else if participants[1].is_some() && turn.choices.len() != 1 {
                        update -= participant_weight * 0.47;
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
        let better = |a: &Hypothesis, b: &Hypothesis| {
            b.score
                .total_cmp(&a.score)
                .then(a.parent.cmp(&b.parent))
                .then(a.speaker.cmp(&b.speaker))
        };
        // Enough survivors nearly always stand among the best few, so order the rest only if needed.
        let head = pending.len().min(2 * BEAM_WIDTH);
        if head < pending.len() {
            pending.select_nth_unstable_by(head, better);
        }
        pending[..head].sort_unstable_by(better);
        let mut survivors = Vec::with_capacity(BEAM_WIDTH);
        for at in 0..pending.len() {
            if at == head {
                pending[head..].sort_unstable_by(better);
            }
            let hypothesis = pending[at];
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
        if earlier {
            chosen.push(survivors[0].speaker);
        }
        layers.push(survivors);
    }
    if earlier {
        return;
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

#[cfg(test)]
mod tests {
    use super::{Candidate, Identity, QuoteMerging, Resolution, Turn};
    use crate::heuristic::dialogue::resolver::speech::FEATURE_COUNT;

    fn speakers(
        turns: &[Turn],
        mode: Resolution,
        merging: QuoteMerging,
        earlier: bool,
    ) -> Vec<Option<Identity>> {
        super::speakers(turns, mode, merging, earlier, 1).unwrap()
    }

    fn turn(choices: &[(usize, f32)]) -> Turn {
        Turn {
            choices: choices
                .iter()
                .map(|&(id, score)| Candidate {
                    id: Some(id),
                    score,
                    features: [0.0; FEATURE_COUNT],
                    source: None,
                })
                .collect(),
            listener: None,
            listener_weight: 0.0,
            multiple_addressees: false,
            report: None,
            starts_exchange: false,
            new_paragraph: false,
            responds: false,
            continuity: 1.0,
        }
    }

    #[test]
    fn a_repeated_pair_can_outweigh_a_locally_favored_newcomer_until_the_exchange_ends() {
        let mut turns = [
            turn(&[(0, 0.0)]),
            turn(&[(1, 0.0)]),
            turn(&[(2, 1.75), (0, 0.0)]),
        ];
        turns[2].new_paragraph = true;
        assert_eq!(
            speakers(
                &turns,
                Resolution::Tracker,
                QuoteMerging::Reconstructed,
                false
            )[2],
            Some(0)
        );
        assert_eq!(
            speakers(&turns, Resolution::Tracker, QuoteMerging::Frozen, false)[2],
            Some(2)
        );
        turns[2].starts_exchange = true;
        assert_eq!(
            speakers(
                &turns,
                Resolution::Tracker,
                QuoteMerging::Reconstructed,
                false
            )[2],
            Some(2)
        );
    }

    #[test]
    fn ambiguous_reconstructed_turns_require_support_to_outscore_abstention() {
        let mut weak = turn(&[(1, 0.4)]);
        weak.choices.push(Candidate {
            id: None,
            score: 0.0,
            features: [0.0; FEATURE_COUNT],
            source: None,
        });
        let mut turns = [weak];
        for (merging, expected) in [
            (QuoteMerging::Frozen, Some(1)),
            (QuoteMerging::Reconstructed, None),
        ] {
            assert_eq!(
                speakers(&turns, Resolution::Tracker, merging, false),
                [expected]
            );
        }
        turns[0].choices[0].score = 0.6;
        assert_eq!(
            speakers(
                &turns,
                Resolution::Tracker,
                QuoteMerging::Reconstructed,
                false
            ),
            [Some(1)]
        );
    }

    #[test]
    fn earlier_choices_use_the_tracker_state_at_each_turn() {
        let turns = [turn(&[(0, 1.0), (1, 0.9)]), turn(&[(1, 2.0)])];
        assert_eq!(
            speakers(
                &turns,
                Resolution::Tracker,
                QuoteMerging::Reconstructed,
                false
            ),
            [Some(1), Some(1)]
        );
        assert_eq!(
            speakers(
                &turns,
                Resolution::Tracker,
                QuoteMerging::Reconstructed,
                true
            ),
            [Some(0), Some(1)]
        );
    }
}
