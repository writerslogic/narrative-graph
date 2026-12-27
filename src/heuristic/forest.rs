//! Boosted decision trees read from a table built into the library.

use std::sync::OnceLock;

/// A leaf's marker in place of a feature index.
const LEAF: u8 = u8::MAX;
const NODE_BYTES: usize = 7;
/// Rows scored side by side, so that the compiler can use whatever vector registers there are.
const LANES: usize = 32;
const GROUP: usize = 4;

// Independent extrema let the compiler compare several rows at once.
fn bounds(values: &mut [f32]) -> (f32, f32) {
    let mut low = [f32::INFINITY; GROUP];
    let mut high = [f32::NEG_INFINITY; GROUP];
    for group in values.chunks_exact_mut(GROUP) {
        for lane in 0..GROUP {
            let value = &mut group[lane];
            // NaN and positive infinity both fail every finite split.
            if value.is_nan() {
                *value = f32::INFINITY;
            }
            if *value < low[lane] {
                low[lane] = *value;
            }
            if *value > high[lane] {
                high[lane] = *value;
            }
        }
    }
    (
        low.into_iter().fold(f32::INFINITY, f32::min),
        high.into_iter().fold(f32::NEG_INFINITY, f32::max),
    )
}

/// A node as stored: the left child follows directly, the right one after `right` steps.
struct Node {
    feature: u8,
    right: u16,
    /// The split point, or the leaf's contribution.
    value: f32,
}

trait Leaves:
    Copy + std::ops::BitAnd<Output = Self> + std::ops::BitOr<Output = Self> + std::ops::BitAndAssign
{
    const ALL: Self;
    fn narrowed(keeps: u32) -> Self;
    fn all_if(passes: bool) -> Self;
    fn leftmost(self) -> usize;
}

impl Leaves for u32 {
    const ALL: Self = Self::MAX;
    fn narrowed(keeps: u32) -> Self {
        keeps
    }
    fn all_if(passes: bool) -> Self {
        Self::from(passes).wrapping_neg()
    }
    fn leftmost(self) -> usize {
        self.trailing_zeros() as usize
    }
}

impl Leaves for u16 {
    const ALL: Self = Self::MAX;
    fn narrowed(keeps: u32) -> Self {
        keeps as Self
    }
    fn all_if(passes: bool) -> Self {
        Self::from(passes).wrapping_neg()
    }
    fn leftmost(self) -> usize {
        self.trailing_zeros() as usize
    }
}

struct Split {
    feature: u8,
    point: f32,
    tree: u16,
    /// The leaves that stay possible, the leftmost leaf of the tree in the lowest bit.
    keeps: u32,
}

/// The trees turned inside out: every split on a feature together, in rising order, so a row meets
/// each split at most once and stops at the first split point it does not pass. Where several leaves
/// of a tree stay possible, the leftmost is the one the tree would have reached.
struct Table<M> {
    keeps: Vec<(u16, M)>,
    points: Vec<(f32, usize)>,
    ends: Vec<usize>,
    /// Every leaf, tree by tree.
    leaves: Vec<f32>,
    /// Where each tree's leaves start.
    starts: Vec<usize>,
}

enum Scorer {
    Narrow(Table<u16>),
    Wide(Table<u32>),
}

pub(super) struct Forest {
    table: &'static [u8],
    scorer: OnceLock<Scorer>,
}

pub(super) static SPEAKERS_FIRST: Forest = Forest::new(include_bytes!("forest/speakers-1.bin"));
pub(super) static SPEAKERS_SECOND: Forest = Forest::new(include_bytes!("forest/speakers-2.bin"));
pub(super) static SPEAKERS_THIRD: Forest = Forest::new(include_bytes!("forest/speakers-3.bin"));
pub(super) static LISTENERS: Forest = Forest::new(include_bytes!("forest/listeners.bin"));
pub(super) static LISTENERS_SECOND: Forest = Forest::new(include_bytes!("forest/listeners-2.bin"));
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
            let mut splits: Vec<Split> = Vec::new();
            let (mut leaves, mut starts) = (Vec::new(), Vec::new());
            let mut widest = 0;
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
                widest = widest.max(seen);
                for (at, node) in tree.iter().enumerate() {
                    if node.feature == LEAF {
                        leaves.push(node.value);
                        continue;
                    }
                    let (first, end) = (before[at], before[at + usize::from(node.right)]);
                    let left = (u32::MAX >> (u32::BITS - (end - first))) << first;
                    splits.push(Split {
                        feature: node.feature,
                        point: node.value,
                        tree: index as u16,
                        keeps: !left,
                    });
                }
            }
            splits.sort_by(|a, b| a.feature.cmp(&b.feature).then(a.point.total_cmp(&b.point)));
            if widest <= u16::BITS {
                Scorer::Narrow(Table::new(&splits, leaves, starts))
            } else {
                Scorer::Wide(Table::new(&splits, leaves, starts))
            }
        })
    }

    /// The fitted score of each row's evidence. [`choose`] turns the scores of competing answers
    /// into chances.
    pub(super) fn scores<const N: usize>(&self, rows: &[[f32; N]]) -> Vec<f32> {
        match self.scorer() {
            Scorer::Narrow(table) => table.scores::<N, 64>(rows),
            Scorer::Wide(table) => table.scores::<N, LANES>(rows),
        }
    }
}

impl<M: Leaves> Table<M> {
    fn new(splits: &[Split], leaves: Vec<f32>, starts: Vec<usize>) -> Self {
        let features = splits.last().map_or(0, |s| usize::from(s.feature) + 1);
        let mut points: Vec<(f32, usize)> = Vec::new();
        let mut ends = Vec::with_capacity(features);
        let mut at = 0;
        for feature in 0..features {
            let first = points.len();
            while let Some(split) = splits.get(at).filter(|s| usize::from(s.feature) == feature) {
                at += 1;
                match points[first..].last_mut() {
                    Some(last) if last.0.to_bits() == split.point.to_bits() => last.1 = at,
                    _ => points.push((split.point, at)),
                }
            }
            ends.push(points.len());
        }
        Self {
            keeps: splits
                .iter()
                .map(|s| (s.tree, M::narrowed(s.keeps)))
                .collect(),
            points,
            ends,
            leaves,
            starts,
        }
    }

    fn scores<const N: usize, const LANES: usize>(&self, rows: &[[f32; N]]) -> Vec<f32> {
        assert_eq!(LANES % GROUP, 0);
        let mut result = Vec::with_capacity(rows.len());
        // What each tree's leaves still allow: for all the rows alike, and row by row.
        let mut common = vec![M::ALL; self.starts.len()];
        let mut possible = vec![[M::ALL; LANES]; self.starts.len()];
        for rows in rows.chunks(LANES) {
            let mut sums = [0.0f32; LANES];
            common.fill(M::ALL);
            possible.fill([M::ALL; LANES]);
            let (mut from, mut split) = (0, 0);
            for (feature, &end) in self.ends.iter().enumerate() {
                let points = &self.points[from..end];
                from = end;
                let Some(&(_, last)) = points.last() else {
                    continue;
                };
                let mut values = [rows[0][feature]; LANES];
                for (value, row) in values.iter_mut().zip(rows) {
                    *value = row[feature];
                }
                let mut varying = points;
                if points.len() > 1 {
                    let (low, high) = bounds(&mut values);
                    let (passed, rest) = points.split_at(points.partition_point(|p| p.0 < low));
                    let passed = passed.last().map_or(split, |p| p.1);
                    for &(tree, keeps) in &self.keeps[split..passed] {
                        common[usize::from(tree)] &= keeps;
                    }
                    split = passed;
                    varying = &rest[..rest.partition_point(|p| p.0 < high)];
                }
                for &(point, stop) in varying {
                    let mut passes = [M::ALL; LANES];
                    for lane in 0..LANES {
                        passes[lane] = M::all_if(values[lane] <= point);
                    }
                    for &(tree, keeps) in &self.keeps[split..stop] {
                        let leaves = &mut possible[usize::from(tree)];
                        let mut left = *leaves;
                        for lane in 0..LANES {
                            left[lane] &= keeps | passes[lane];
                        }
                        *leaves = left;
                    }
                    split = stop;
                }
                split = last;
            }
            for ((&start, &common), leaves) in self.starts.iter().zip(&common).zip(&possible) {
                for (scores, masks) in sums.chunks_exact_mut(GROUP).zip(leaves.chunks_exact(GROUP))
                {
                    for lane in 0..GROUP {
                        scores[lane] += self.leaves[start + (masks[lane] & common).leftmost()];
                    }
                }
            }
            result.extend_from_slice(&sums[..rows.len()]);
        }
        result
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
    use crate::heuristic::dialogue::resolver::diction::DICTION;
    use crate::heuristic::dialogue::resolver::reread::{AROUND, HEARD, LOCAL, NEARBY};
    use crate::heuristic::referents::{listeners, EVIDENCE};

    #[test]
    fn every_path_ends_in_a_leaf_and_reads_known_evidence() {
        for (forest, width) in [
            (&SPEAKERS_FIRST, LOCAL + AROUND),
            (&SPEAKERS_SECOND, LOCAL + NEARBY + HEARD + DICTION + AROUND),
            (&SPEAKERS_THIRD, LOCAL + NEARBY + HEARD + DICTION + AROUND),
            (&LISTENERS, listeners::EVIDENCE),
            (&LISTENERS_SECOND, listeners::EVIDENCE + listeners::EARLIER),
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
        const WIDTH: usize = LOCAL + NEARBY + HEARD + DICTION + AROUND;
        for forest in [
            &SPEAKERS_FIRST,
            &SPEAKERS_SECOND,
            &SPEAKERS_THIRD,
            &LISTENERS,
            &LISTENERS_SECOND,
            &REFERENTS,
        ] {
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
            let mut rows: Vec<[f32; WIDTH]> = (0..61)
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
            rows.extend([
                [0.0; WIDTH],
                [-0.0; WIDTH],
                [f32::INFINITY; WIDTH],
                [f32::NEG_INFINITY; WIDTH],
                [f32::NAN; WIDTH],
            ]);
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
            for count in [
                0,
                1,
                GROUP - 1,
                GROUP,
                GROUP + 1,
                LANES - 1,
                LANES,
                LANES + 1,
                63,
                64,
                65,
                rows.len(),
            ] {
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
