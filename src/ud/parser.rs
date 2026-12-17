//! Unlabeled arc-hybrid dependency parsing trained with a dynamic oracle (Goldberg and Nivre,
//! "Training Deterministic Parsers with Non-Deterministic Oracles", TACL 2013), then a labeler
//! that names each arc from the finished tree.

use super::conllu::{feature as feature_of, Sentence};
use super::io::{Reader, Writer};
use super::perceptron::{feature, Perceptron};
use super::Rng;
use crate::error::Result;
use std::collections::BTreeSet;

const SHIFT: usize = 0;
const LEFT: usize = 1;
const RIGHT: usize = 2;
const NONE: usize = usize::MAX;
/// Epochs before training follows its own predictions where they cost arcs.
const EXPLORE_FROM: usize = 1;

/// One sentence's words as the parser reads them; index 0 is the root.
pub(super) struct Words {
    lower: Vec<String>,
    upos: Vec<String>,
    morph: Vec<String>,
}

impl Words {
    pub fn new(forms: &[String], upos: &[String], feats: &[String]) -> Self {
        let mut lower = vec!["<root>".to_string()];
        lower.extend(forms.iter().map(|f| f.to_lowercase()));
        let mut tags = vec!["ROOT".to_string()];
        tags.extend(upos.iter().cloned());
        let mut morph = vec![String::new()];
        morph.extend(feats.iter().map(|f| {
            ["Case", "VerbForm", "PronType", "Person"]
                .iter()
                .map(|c| feature_of(f, c).unwrap_or(""))
                .collect::<Vec<_>>()
                .join("/")
        }));
        Self {
            lower,
            upos: tags,
            morph,
        }
    }

    fn len(&self) -> usize {
        self.lower.len() - 1
    }

    fn w(&self, i: usize) -> &str {
        self.lower.get(i).map_or("<none>", String::as_str)
    }

    fn p(&self, i: usize) -> &str {
        self.upos.get(i).map_or("<none>", String::as_str)
    }

    fn m(&self, i: usize) -> &str {
        self.morph.get(i).map_or("<none>", String::as_str)
    }
}

struct State {
    stack: Vec<usize>,
    next: usize,
    count: usize,
    heads: Vec<usize>,
    leftmost: Vec<usize>,
    rightmost: Vec<usize>,
    /// The second leftmost and second rightmost children.
    leftmost2: Vec<usize>,
    rightmost2: Vec<usize>,
    lefts: Vec<u8>,
    rights: Vec<u8>,
}

impl State {
    fn new(count: usize) -> Self {
        Self {
            stack: vec![0],
            next: 1,
            count,
            heads: vec![NONE; count + 1],
            leftmost: vec![NONE; count + 1],
            rightmost: vec![NONE; count + 1],
            leftmost2: vec![NONE; count + 1],
            rightmost2: vec![NONE; count + 1],
            lefts: vec![0; count + 1],
            rights: vec![0; count + 1],
        }
    }

    fn done(&self) -> bool {
        self.next > self.count && self.stack.len() == 1
    }

    fn valid(&self, t: usize) -> bool {
        let buffered = self.next <= self.count;
        match t {
            SHIFT => buffered,
            LEFT => buffered && self.stack.len() >= 2,
            RIGHT => self.stack.len() >= 3 || (self.stack.len() == 2 && !buffered),
            _ => false,
        }
    }

    fn s(&self, depth: usize) -> usize {
        self.stack
            .len()
            .checked_sub(depth + 1)
            .map_or(NONE, |i| self.stack[i])
    }

    fn b(&self, offset: usize) -> usize {
        let i = self.next + offset;
        if i <= self.count {
            i
        } else {
            NONE
        }
    }

    fn attach(&mut self, head: usize, dependent: usize) {
        self.heads[dependent] = head;
        if dependent < head {
            self.lefts[head] = self.lefts[head].saturating_add(1);
            if self.leftmost[head] == NONE || dependent < self.leftmost[head] {
                self.leftmost2[head] = self.leftmost[head];
                self.leftmost[head] = dependent;
            } else if self.leftmost2[head] == NONE || dependent < self.leftmost2[head] {
                self.leftmost2[head] = dependent;
            }
        } else {
            self.rights[head] = self.rights[head].saturating_add(1);
            if self.rightmost[head] == NONE || dependent > self.rightmost[head] {
                self.rightmost2[head] = self.rightmost[head];
                self.rightmost[head] = dependent;
            } else if self.rightmost2[head] == NONE || dependent > self.rightmost2[head] {
                self.rightmost2[head] = dependent;
            }
        }
    }

    fn apply(&mut self, t: usize) {
        match t {
            SHIFT => {
                self.stack.push(self.next);
                self.next += 1;
            }
            LEFT => {
                let s0 = self.stack.pop().expect("valid LEFT has a stack");
                self.attach(self.next, s0);
            }
            _ => {
                let s0 = self.stack.pop().expect("valid RIGHT has a stack");
                let s1 = *self.stack.last().expect("valid RIGHT has a governor");
                self.attach(s1, s0);
            }
        }
    }

    /// Gold arcs a transition makes unreachable, for gold governors `gold` (index 0 unused).
    fn cost(&self, t: usize, gold: &[usize]) -> usize {
        let b = self.next;
        let buffered_children = |s: usize| (b..=self.count).filter(|&d| gold[d] == s).count();
        match t {
            SHIFT => {
                let s0 = self.s(0);
                let children = self
                    .stack
                    .iter()
                    .filter(|&&s| s != 0 && gold[s] == b)
                    .count();
                let lost_head = gold[b] != s0 && self.stack.contains(&gold[b]);
                children + usize::from(lost_head)
            }
            LEFT => {
                let s0 = self.s(0);
                let s1 = self.s(1);
                let head = gold[s0];
                buffered_children(s0) + usize::from(head != b && (head == s1 || head > b))
            }
            _ => {
                let s0 = self.s(0);
                buffered_children(s0) + usize::from(gold[s0] >= b && b <= self.count)
            }
        }
    }
}

fn distance(a: usize, b: usize) -> &'static str {
    match a.abs_diff(b) {
        0 => "0",
        1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        5..=7 => "5",
        _ => "8",
    }
}

fn transition_features(state: &State, words: &Words, out: &mut Vec<u64>) {
    out.clear();
    let (s0, s1, s2) = (state.s(0), state.s(1), state.s(2));
    let (b0, b1, b2) = (state.b(0), state.b(1), state.b(2));
    let child = |v: &[usize], i: usize| if i == NONE { NONE } else { v[i] };
    let s0l = child(&state.leftmost, s0);
    let s0r = child(&state.rightmost, s0);
    let s1r = child(&state.rightmost, s1);
    let b0l = child(&state.leftmost, b0);
    let (w, p, m) = (|i| words.w(i), |i| words.p(i), |i| words.m(i));
    let f = &mut |t: u8, parts: &[&str]| out.push(feature(t, parts));
    f(0, &[]);
    f(1, &[w(s0)]);
    f(2, &[p(s0)]);
    f(3, &[w(s0), p(s0)]);
    f(4, &[w(s1)]);
    f(5, &[p(s1)]);
    f(6, &[w(s1), p(s1)]);
    f(7, &[p(s2)]);
    f(8, &[w(b0)]);
    f(9, &[p(b0)]);
    f(10, &[w(b0), p(b0)]);
    f(11, &[w(b1)]);
    f(12, &[p(b1)]);
    f(13, &[w(b1), p(b1)]);
    f(14, &[p(b2)]);
    f(15, &[w(s0), w(b0)]);
    f(16, &[p(s0), p(b0)]);
    f(17, &[w(s0), p(b0)]);
    f(18, &[p(s0), w(b0)]);
    f(19, &[w(s0), p(s0), p(b0)]);
    f(20, &[p(s0), w(b0), p(b0)]);
    f(21, &[p(s1), p(s0)]);
    f(22, &[w(s1), w(s0)]);
    f(23, &[p(s1), w(s0)]);
    f(24, &[w(s1), p(s0)]);
    f(25, &[p(s0), p(b0), p(b1)]);
    f(26, &[p(s1), p(s0), p(b0)]);
    f(27, &[p(s2), p(s1), p(s0)]);
    f(28, &[p(b0), p(b1), p(b2)]);
    f(29, &[p(s0), p(s0l), p(b0)]);
    f(30, &[p(s0), p(s0r), p(b0)]);
    f(31, &[p(s0), p(b0), p(b0l)]);
    f(32, &[p(s1), p(s1r), p(s0)]);
    let d0 = if s0 != NONE && b0 != NONE {
        distance(s0, b0)
    } else {
        "-"
    };
    let d1 = if s1 != NONE && s0 != NONE {
        distance(s1, s0)
    } else {
        "-"
    };
    f(33, &[d0, p(s0), p(b0)]);
    f(34, &[d0, w(s0)]);
    f(35, &[d0, w(b0)]);
    f(36, &[d1, p(s1), p(s0)]);
    const COUNTS: [&str; 5] = ["0", "1", "2", "3", "4"];
    let valency = |v: &[u8], i: usize| {
        COUNTS[if i == NONE {
            0
        } else {
            usize::from(v[i].min(4))
        }]
    };
    f(37, &[p(s0), valency(&state.lefts, s0)]);
    f(38, &[p(s0), valency(&state.rights, s0)]);
    f(39, &[p(b0), valency(&state.lefts, b0)]);
    f(40, &[m(s0), m(b0)]);
    f(41, &[p(s0), m(s0)]);
    f(42, &[p(b0), m(b0)]);
    f(43, &[m(s1), m(s0)]);
    f(44, &[w(s0l), p(s0)]);
    f(45, &[w(b0l), p(b0)]);
    f(46, &[p(s0), p(b0), m(s0), m(b0)]);
    // Second children, words beside valency and distance, and the second stack item's children.
    let s0l2 = child(&state.leftmost2, s0);
    let s0r2 = child(&state.rightmost2, s0);
    let b0l2 = child(&state.leftmost2, b0);
    let s1l = child(&state.leftmost, s1);
    f(47, &[p(s0), p(s0l), p(s0l2)]);
    f(48, &[p(s0), p(s0r), p(s0r2)]);
    f(49, &[p(b0), p(b0l), p(b0l2)]);
    f(50, &[w(s0), valency(&state.lefts, s0)]);
    f(51, &[w(s0), valency(&state.rights, s0)]);
    f(52, &[w(b0), valency(&state.lefts, b0)]);
    f(53, &[p(s1l), p(s1), p(s0)]);
    f(54, &[w(s0r), p(s0)]);
    f(55, &[d0, w(s0), w(b0)]);
    f(56, &[p(b1), m(b1)]);
}

/// Features for naming the arc from `head` to `d` in a finished tree.
fn label_features(d: usize, head: usize, heads: &[usize], words: &Words, out: &mut Vec<u64>) {
    out.clear();
    let (w, p, m) = (|i| words.w(i), |i| words.p(i), |i| words.m(i));
    let dir = if head < d { "R" } else { "L" };
    let dist = distance(d, head);
    let children: Vec<usize> = (1..heads.len()).filter(|&c| heads[c] == d).collect();
    let kinds: BTreeSet<&str> = children.iter().map(|&c| p(c)).collect();
    let kinds = kinds.into_iter().collect::<Vec<_>>().join(",");
    let case_word = children
        .iter()
        .find(|&&c| matches!(p(c), "ADP" | "SCONJ"))
        .map_or("-", |&c| w(c));
    // Nominal siblings on the same side of the governor and nearer to it.
    let nearer = (1..heads.len())
        .filter(|&s| {
            s != d
                && heads[s] == head
                && matches!(p(s), "NOUN" | "PROPN" | "PRON")
                && (s < head) == (d < head)
                && s.abs_diff(head) < d.abs_diff(head)
        })
        .count()
        .min(2)
        .to_string();
    let suffix: String = {
        let word = w(d);
        let count = word.chars().count();
        word.chars().skip(count.saturating_sub(3)).collect()
    };
    let previous = p(d - 1);
    let next = if d < words.len() { p(d + 1) } else { "</s>" };
    let f = &mut |t: u8, parts: &[&str]| out.push(feature(t, parts));
    f(0, &[]);
    f(1, &[w(d)]);
    f(2, &[p(d)]);
    f(3, &[m(d)]);
    f(4, &[w(head)]);
    f(5, &[p(head)]);
    f(6, &[m(head)]);
    f(7, &[p(d), p(head)]);
    f(8, &[p(d), p(head), dir]);
    f(9, &[p(d), p(head), dir, dist]);
    f(10, &[w(d), p(head)]);
    f(11, &[p(d), w(head)]);
    f(12, &[w(d), w(head)]);
    f(13, &[p(d), &suffix]);
    f(14, &[p(d), &kinds]);
    f(15, &[p(d), case_word]);
    f(16, &[p(d), case_word, p(head)]);
    f(17, &[p(d), p(head), dir, &nearer]);
    f(18, &[previous, p(d)]);
    f(19, &[p(d), next]);
    f(20, &[m(d), p(head), dir]);
    f(21, &[p(d), m(d), p(head), m(head)]);
    f(22, &[w(d), dir]);
}

#[derive(Default)]
pub(super) struct Parser {
    transitions: Perceptron,
    labels: Perceptron,
}

impl Parser {
    pub fn train(sentences: &[Sentence], epochs: usize, rng: &mut Rng) -> Self {
        let labels: BTreeSet<String> = sentences
            .iter()
            .flat_map(|s| s.words.iter().map(|w| w.deprel.clone()))
            .collect();
        let mut parser = Self {
            transitions: Perceptron::new(vec!["shift".into(), "left".into(), "right".into()]),
            labels: Perceptron::new(labels.into_iter().collect()),
        };
        let prepared: Vec<(Words, Vec<usize>, Vec<String>)> = sentences
            .iter()
            .map(|s| {
                let forms: Vec<String> = s.words.iter().map(|w| w.form.clone()).collect();
                let upos: Vec<String> = s.words.iter().map(|w| w.upos.clone()).collect();
                let feats: Vec<String> = s.words.iter().map(|w| w.feats.clone()).collect();
                let mut gold = vec![NONE];
                gold.extend(s.words.iter().map(|w| w.head));
                let mut deprels = vec![String::new()];
                deprels.extend(s.words.iter().map(|w| w.deprel.clone()));
                (Words::new(&forms, &upos, &feats), gold, deprels)
            })
            .filter(|(_, gold, _)| gold[1..].iter().all(|&h| h < gold.len()))
            .collect();
        let mut order: Vec<usize> = (0..prepared.len()).collect();
        let mut features = Vec::new();
        let mut scores = Vec::new();
        for epoch in 0..epochs {
            rng.shuffle(&mut order);
            for &index in &order {
                let (words, gold, deprels) = &prepared[index];
                let mut state = State::new(words.len());
                while !state.done() {
                    transition_features(&state, words, &mut features);
                    let model = &mut parser.transitions;
                    model.scores(&features, &mut scores);
                    let Some(guess) = model.best(&scores, |t| state.valid(t)) else {
                        break;
                    };
                    let costs: Vec<usize> = (0..3)
                        .map(|t| {
                            if state.valid(t) {
                                state.cost(t, gold)
                            } else {
                                NONE
                            }
                        })
                        .collect();
                    let least = *costs.iter().min().expect("three transitions");
                    let best = model
                        .best(&scores, |t| costs[t] == least)
                        .expect("a valid transition has the least cost");
                    model.tick();
                    if costs[guess] > least {
                        model.update(&features, best, guess);
                    }
                    let follow = if epoch >= EXPLORE_FROM && rng.chance(0.9) {
                        guess
                    } else {
                        best
                    };
                    state.apply(follow);
                }
                for d in 1..gold.len() {
                    label_features(d, gold[d], gold, words, &mut features);
                    let model = &mut parser.labels;
                    model.scores(&features, &mut scores);
                    let guess = model.best(&scores, |_| true).unwrap_or(0);
                    let truth = model.class(&deprels[d]).unwrap_or(guess);
                    model.tick();
                    model.update(&features, truth, guess);
                }
            }
        }
        parser.transitions.average();
        parser.labels.average();
        parser
    }

    /// Governors (1-based, 0 for the root) and relations for a sentence's words.
    pub fn parse(&self, words: &Words) -> (Vec<usize>, Vec<String>) {
        let mut state = State::new(words.len());
        let mut features = Vec::new();
        let mut scores = Vec::new();
        while !state.done() {
            transition_features(&state, words, &mut features);
            self.transitions.scores(&features, &mut scores);
            let Some(t) = self.transitions.best(&scores, |t| state.valid(t)) else {
                break;
            };
            state.apply(t);
        }
        let heads: Vec<usize> = state
            .heads
            .iter()
            .map(|&h| if h == NONE { 0 } else { h })
            .collect();
        let deprels = (1..heads.len())
            .map(|d| {
                if heads[d] == 0 {
                    return "root".to_string();
                }
                label_features(d, heads[d], &heads, words, &mut features);
                self.labels.scores(&features, &mut scores);
                self.labels
                    .best(&scores, |c| self.labels.classes[c] != "root")
                    .map(|c| self.labels.classes[c].clone())
                    .unwrap_or_default()
            })
            .collect();
        (heads[1..].to_vec(), deprels)
    }

    pub fn write(&self, out: &mut Writer) {
        self.transitions.write(out);
        self.labels.write(out);
    }

    pub fn read(input: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            transitions: Perceptron::read(input)?,
            labels: Perceptron::read(input)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oracle_rebuilds_every_projective_tree() {
        // Governors for: root(2) <- 1, 3 <- 4? Several small projective trees.
        for gold in [
            vec![NONE, 2, 0, 2],
            vec![NONE, 0, 1, 2, 3],
            vec![NONE, 3, 3, 0, 5, 3],
            vec![NONE, 4, 1, 1, 0, 4, 7, 5],
        ] {
            let mut state = State::new(gold.len() - 1);
            while !state.done() {
                let t = (0..3)
                    .find(|&t| state.valid(t) && state.cost(t, &gold) == 0)
                    .expect("a zero-cost transition exists for a projective tree");
                state.apply(t);
            }
            let heads: Vec<usize> = state.heads[1..].to_vec();
            assert_eq!(heads, gold[1..].to_vec());
        }
    }
}
