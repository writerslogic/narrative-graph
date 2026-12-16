//! Boosted decision trees read from a table built into the library.

use std::sync::OnceLock;

/// A leaf's marker in place of a feature index.
const LEAF: u8 = u8::MAX;
const NODE_BYTES: usize = 7;
/// Rows scored side by side, so that the compiler can use whatever vector registers there are.
const LANES: usize = 32;

/// A node as stored: the left child follows directly, the right one after `right` steps.
struct Node {
    feature: u8,
    right: u16,
    /// The split point, or the leaf's contribution.
    value: f32,
}

/// One split. A row above the split point cannot end in any leaf on the split's left.
struct Split {
    point: f32,
    tree: u16,
    /// The leaves that stay possible, the leftmost leaf of the tree in the lowest bit.
    keeps: u32,
}

/// The trees turned inside out: every split on a feature together, in rising order, so a row meets
/// each split at most once and stops at the first split point it does not pass. Where several leaves
/// of a tree stay possible, the leftmost is the one the tree would have reached.
struct Scorer {
    splits: Vec<Split>,
    /// Where each feature's splits end.
    ends: Vec<usize>,
    /// Every leaf, tree by tree.
    leaves: Vec<f32>,
    /// Where each tree's leaves start.
    starts: Vec<usize>,
}

pub(super) struct Forest {
    table: &'static [u8],
    scorer: OnceLock<Scorer>,
}

pub(super) static SPEAKERS_FIRST: Forest = Forest::new(include_bytes!("forest/speakers-1.bin"));
pub(super) static SPEAKERS_SECOND: Forest = Forest::new(include_bytes!("forest/speakers-2.bin"));
pub(super) static LISTENERS: Forest = Forest::new(include_bytes!("forest/listeners.bin"));
pub(super) static REFERENTS: Forest = Forest::new(include_bytes!("forest/referents.bin"));

impl Forest {
    const fn new(table: &'static [u8]) -> Self {
        Self {
            table,
            scorer: OnceLock::new(),
        }
    }

    /// Each tree is a little-endian node count and its nodes, every node before its children.
    fn trees(&self) -> impl Iterator<Item = Vec<Node>> {
        let mut rest = self.table;
        std::iter::from_fn(move || {
            let [low, high, nodes @ ..] = rest else {
                return None;
            };
            let size = usize::from(u16::from_le_bytes([*low, *high])) * NODE_BYTES;
            let (tree, after) = nodes.split_at(size);
            rest = after;
            Some(
                tree.chunks_exact(NODE_BYTES)
                    .map(|n| Node {
                        feature: n[0],
                        right: u16::from_le_bytes([n[1], n[2]]),
                        value: f32::from_le_bytes([n[3], n[4], n[5], n[6]]),
                    })
                    .collect(),
            )
        })
    }

    fn scorer(&self) -> &Scorer {
        self.scorer.get_or_init(|| {
            let mut splits: Vec<(u8, Split)> = Vec::new();
            let (mut leaves, mut starts) = (Vec::new(), Vec::new());
            for (index, tree) in self.trees().enumerate() {
                starts.push(leaves.len());
                // Children follow their parent, so the nodes stand in the order of their leaves.
                let mut before = Vec::with_capacity(tree.len() + 1);
                let mut seen = 0u32;
                for node in &tree {
                    before.push(seen);
                    seen += u32::from(node.feature == LEAF);
                }
                debug_assert!(seen <= u32::BITS);
                for (at, node) in tree.iter().enumerate() {
                    if node.feature == LEAF {
                        leaves.push(node.value);
                        continue;
                    }
                    let (first, end) = (before[at], before[at + usize::from(node.right)]);
                    let left = (u32::MAX >> (u32::BITS - (end - first))) << first;
                    splits.push((
                        node.feature,
                        Split {
                            point: node.value,
                            tree: index as u16,
                            keeps: !left,
                        },
                    ));
                }
            }
            splits.sort_by(|(f, a), (g, b)| f.cmp(g).then(a.point.total_cmp(&b.point)));
            let features = splits.last().map_or(0, |(f, _)| usize::from(*f) + 1);
            let ends = (0..features)
                .map(|f| splits.partition_point(|(g, _)| usize::from(*g) <= f))
                .collect();
            Scorer {
                splits: splits.into_iter().map(|(_, split)| split).collect(),
                ends,
                leaves,
                starts,
            }
        })
    }

    /// The fitted score of each row's evidence. [`choose`] turns the scores of competing answers
    /// into chances.
    pub(super) fn scores<const N: usize>(&self, rows: &[[f32; N]]) -> Vec<f32> {
        let scorer = self.scorer();
        let mut sums = vec![0.0f32; rows.len()];
        // What each tree's leaves still allow: for all the rows alike, and row by row.
        let mut common = vec![u32::MAX; scorer.starts.len()];
        let mut possible = vec![[u32::MAX; LANES]; scorer.starts.len()];
        for (sums, rows) in sums.chunks_mut(LANES).zip(rows.chunks(LANES)) {
            common.fill(u32::MAX);
            possible.fill([u32::MAX; LANES]);
            let mut from = 0;
            for (feature, &end) in scorer.ends.iter().enumerate() {
                let mut values = [rows[0][feature]; LANES];
                for (value, row) in values.iter_mut().zip(rows) {
                    *value = row[feature];
                }
                let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
                for value in &mut values {
                    // Neither is at most any split point.
                    if value.is_nan() {
                        *value = f32::INFINITY;
                    }
                    low = low.min(*value);
                    high = high.max(*value);
                }
                let splits = &scorer.splits[from..end];
                let (passed, rest) = splits.split_at(splits.partition_point(|s| s.point < low));
                for split in passed {
                    common[usize::from(split.tree)] &= split.keeps;
                }
                for split in &rest[..rest.partition_point(|s| s.point < high)] {
                    let leaves = &mut possible[usize::from(split.tree)];
                    // Worked out in full before it is written back, or the compiler takes the
                    // lanes one at a time.
                    let (point, keeps) = (split.point, split.keeps);
                    let mut left = *leaves;
                    for lane in 0..LANES {
                        left[lane] &= keeps | u32::from(values[lane] <= point).wrapping_neg();
                    }
                    *leaves = left;
                }
                from = end;
            }
            for ((&start, common), leaves) in scorer.starts.iter().zip(&common).zip(&possible) {
                for (sum, leaves) in sums.iter_mut().zip(leaves) {
                    *sum += scorer.leaves[start + (leaves & common).trailing_zeros() as usize];
                }
            }
        }
        sums
    }
}

/// Turn the scores of competing answers into chances. What is left of one is the chance that none
/// of them is right, which always scores zero.
pub(super) fn choose(scores: &mut [f32]) {
    let top = scores.iter().copied().fold(0.0, f32::max);
    let sum = scores.iter().map(|s| (s - top).exp()).sum::<f32>() + (-top).exp();
    for score in scores {
        *score = (*score - top).exp() / sum;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heuristic::dialogue::resolver::reread::{LOCAL, NEARBY};
    use crate::heuristic::referents::{listeners, EVIDENCE};

    #[test]
    fn every_path_ends_in_a_leaf_and_reads_known_evidence() {
        for (forest, width) in [
            (&SPEAKERS_FIRST, LOCAL),
            (&SPEAKERS_SECOND, LOCAL + NEARBY),
            (&LISTENERS, listeners::EVIDENCE),
            (&REFERENTS, EVIDENCE),
        ] {
            for tree in forest.trees() {
                for (at, node) in tree.iter().enumerate() {
                    assert!(node.value.is_finite());
                    if node.feature != LEAF {
                        assert!(usize::from(node.feature) < width);
                        assert!(node.right > 1 && at + usize::from(node.right) < tree.len());
                    }
                }
                assert!(tree.last().is_some_and(|node| node.feature == LEAF));
                let leaves = tree.iter().filter(|node| node.feature == LEAF).count();
                assert!(leaves <= u32::BITS as usize);
            }
        }
    }

    #[test]
    fn scores_are_those_of_walking_every_tree() {
        const WIDTH: usize = LOCAL + NEARBY;
        for forest in [&SPEAKERS_FIRST, &SPEAKERS_SECOND, &LISTENERS, &REFERENTS] {
            let trees: Vec<_> = forest.trees().collect();
            // Values on, just above and just below split points, and some that are not numbers.
            let mut points = vec![Vec::new(); WIDTH];
            for node in trees.iter().flatten().filter(|node| node.feature != LEAF) {
                points[usize::from(node.feature)].push(node.value);
            }
            let mut seed = 1u32;
            let mut next = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as usize
            };
            let rows: Vec<[f32; WIDTH]> = (0..61)
                .map(|_| {
                    std::array::from_fn(|f| {
                        let point = match points[f].len() {
                            0 => 0.0,
                            n => points[f][next() % n],
                        };
                        match next() % 16 {
                            0 => f32::NAN,
                            1 => f32::INFINITY,
                            2..=5 => point + point.abs() * 1e-3,
                            6..=9 => point - point.abs() * 1e-3,
                            _ => point,
                        }
                    })
                })
                .collect();
            let walked = |row: &[f32; WIDTH]| {
                trees.iter().fold(0.0f32, |sum, tree| {
                    let mut at = 0;
                    while tree[at].feature != LEAF {
                        at += if row[usize::from(tree[at].feature)] <= tree[at].value {
                            1
                        } else {
                            usize::from(tree[at].right)
                        };
                    }
                    sum + tree[at].value
                })
            };
            for count in [0, 1, LANES - 1, LANES, LANES + 1, rows.len()] {
                let walked: Vec<_> = rows[..count].iter().map(walked).collect();
                assert_eq!(forest.scores(&rows[..count]), walked);
            }
        }
    }

    #[test]
    fn chances_share_one_with_the_answer_that_is_missing() {
        let mut even = [0.0, 0.0];
        choose(&mut even);
        assert!(even.iter().all(|c| (c - 1.0 / 3.0).abs() < 1e-6));
        let mut far = [900.0, -900.0];
        choose(&mut far);
        assert_eq!(far, [1.0, 0.0]);
    }
}
