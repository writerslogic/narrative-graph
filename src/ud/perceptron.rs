//! An averaged multiclass perceptron over hashed sparse features.

use super::io::{Reader, Writer};
use crate::error::{NarrativeGraphError, Result};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Feature keys are already FNV hashes, so the table uses them as they are.
#[derive(Default)]
pub(super) struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = value;
    }
}

type Table = HashMap<u64, u32, BuildHasherDefault<KeyHasher>>;

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// The key of template `template` filled with `parts`.
pub(super) fn feature(template: u8, parts: &[&str]) -> u64 {
    let mut hash = (FNV_OFFSET ^ u64::from(template)).wrapping_mul(FNV_PRIME);
    for part in parts {
        for &b in part.as_bytes() {
            hash = (hash ^ u64::from(b)).wrapping_mul(FNV_PRIME);
        }
        hash = (hash ^ 0x1f).wrapping_mul(FNV_PRIME);
    }
    hash
}

#[derive(Default)]
pub(super) struct Perceptron {
    pub classes: Vec<String>,
    rows: Table,
    weights: Vec<f32>,
    /// Training only: each weight's updates, each scaled by the instance count when it happened.
    scaled: Vec<f64>,
    instances: u64,
    /// A loaded model's rows as stored, in place of `rows` and `weights`: a quarter of the weight
    /// memory, each weight the same `f32` it would be expanded to, and keys without a hash table.
    quantized: Option<Quantized>,
}

#[derive(Default)]
struct Quantized {
    /// Row keys in increasing order; a row's index is its key's position.
    keys: Vec<u64>,
    /// `starts[b]..starts[b + 1]` are the rows whose keys' top bits are `b`. Keys are FNV hashes and
    /// there is one bucket per two to four keys, so a bucket is a short run within a cache line.
    starts: Vec<u32>,
    shift: u32,
    scales: Vec<f32>,
    values: Vec<i8>,
}

impl Quantized {
    fn index(&mut self) {
        let bits = (usize::BITS - (self.keys.len() / 4).leading_zeros()).max(1);
        self.shift = u64::BITS - bits;
        let mut starts = vec![0u32; (1usize << bits) + 1];
        for &key in &self.keys {
            starts[(key >> self.shift) as usize + 1] += 1;
        }
        for b in 1..starts.len() {
            starts[b] += starts[b - 1];
        }
        self.starts = starts;
    }

    fn row(&self, key: u64) -> Option<usize> {
        let bucket = (key >> self.shift) as usize;
        let start = self.starts[bucket] as usize;
        let run = &self.keys[start..self.starts[bucket + 1] as usize];
        run.iter().position(|&k| k == key).map(|i| start + i)
    }
}

impl Perceptron {
    pub fn new(classes: Vec<String>) -> Self {
        Self {
            classes,
            ..Self::default()
        }
    }

    pub fn class(&self, name: &str) -> Option<usize> {
        self.classes.iter().position(|c| c == name)
    }

    pub fn scores(&self, features: &[u64], out: &mut Vec<f32>) {
        let n = self.classes.len();
        out.clear();
        out.resize(n, 0.0);
        if let Some(q) = &self.quantized {
            for &key in features {
                if let Some(row) = q.row(key) {
                    let scale = q.scales[row];
                    let row = row * n;
                    for (score, &v) in out.iter_mut().zip(&q.values[row..row + n]) {
                        *score += f32::from(v) * scale;
                    }
                }
            }
            return;
        }
        for key in features {
            if let Some(&row) = self.rows.get(key) {
                let row = row as usize * n;
                for (score, w) in out.iter_mut().zip(&self.weights[row..row + n]) {
                    *score += w;
                }
            }
        }
    }

    /// The best class among those `allowed` admits.
    pub fn best(&self, scores: &[f32], allowed: impl Fn(usize) -> bool) -> Option<usize> {
        let mut best: Option<usize> = None;
        for (class, &score) in scores.iter().enumerate() {
            if allowed(class) && best.map_or(true, |b| score > scores[b]) {
                best = Some(class);
            }
        }
        best
    }

    /// Counts one training instance; call once per prediction, whether or not it updates.
    pub fn tick(&mut self) {
        self.instances += 1;
    }

    pub fn update(&mut self, features: &[u64], truth: usize, guess: usize) {
        if truth == guess {
            return;
        }
        let n = self.classes.len();
        let now = self.instances as f64;
        for &key in features {
            let next = self.rows.len() as u32;
            let row = *self.rows.entry(key).or_insert(next) as usize;
            if row == self.weights.len() / n {
                self.weights.resize(self.weights.len() + n, 0.0);
                self.scaled.resize(self.scaled.len() + n, 0.0);
            }
            let base = row * n;
            self.weights[base + truth] += 1.0;
            self.scaled[base + truth] += now;
            self.weights[base + guess] -= 1.0;
            self.scaled[base + guess] -= now;
        }
    }

    /// Replaces each weight with its average over training and drops rows that average to nothing.
    pub fn average(&mut self) {
        let n = self.classes.len();
        let count = self.instances.max(1) as f64;
        let mut keep = Table::default();
        let mut weights = Vec::new();
        let mut keys: Vec<(u64, u32)> = self.rows.iter().map(|(&k, &r)| (k, r)).collect();
        keys.sort_unstable();
        for (key, row) in keys {
            let base = row as usize * n;
            let averaged: Vec<f32> = (0..n)
                .map(|c| (f64::from(self.weights[base + c]) - self.scaled[base + c] / count) as f32)
                .collect();
            if averaged.iter().any(|w| w.abs() > 1e-4) {
                keep.insert(key, (weights.len() / n) as u32);
                weights.extend(averaged);
            }
        }
        self.rows = keep;
        self.weights = weights;
        self.scaled = Vec::new();
    }

    /// Writes each row as a scale and one signed byte per class; rows that round to zero are left out.
    pub fn write(&self, out: &mut Writer) {
        let n = self.classes.len();
        out.strs(&self.classes);
        if let Some(q) = &self.quantized {
            out.len(q.keys.len());
            for (row, &key) in q.keys.iter().enumerate() {
                out.u64(key);
                out.f32(q.scales[row]);
                out.0
                    .extend(q.values[row * n..(row + 1) * n].iter().map(|&v| v as u8));
            }
            return;
        }
        let mut keys: Vec<(u64, u32)> = self.rows.iter().map(|(&k, &r)| (k, r)).collect();
        keys.sort_unstable();
        let rows: Vec<(u64, f32, Vec<i8>)> = keys
            .into_iter()
            .filter_map(|(key, row)| {
                let weights = &self.weights[row as usize * n..(row as usize + 1) * n];
                let largest = weights.iter().fold(0f32, |m, w| m.max(w.abs()));
                let scale = largest / 127.0;
                let quantized: Vec<i8> = weights
                    .iter()
                    .map(|w| (w / scale).round().clamp(-127.0, 127.0) as i8)
                    .collect();
                (largest > 0.0).then_some((key, scale, quantized))
            })
            .collect();
        out.len(rows.len());
        for (key, scale, quantized) in rows {
            out.u64(key);
            out.f32(scale);
            out.0.extend(quantized.iter().map(|&q| q as u8));
        }
    }

    pub fn read(input: &mut Reader<'_>) -> Result<Self> {
        let classes = input.strs()?;
        let n = classes.len();
        let count = input.len(12 + n)?;
        let mut q = Quantized {
            keys: Vec::with_capacity(count),
            scales: Vec::with_capacity(count),
            values: Vec::with_capacity(count * n),
            ..Quantized::default()
        };
        for _ in 0..count {
            let key = input.u64()?;
            if q.keys.last().is_some_and(|&last| last >= key) {
                return Err(NarrativeGraphError::InvalidParserModel(
                    "feature keys not in increasing order",
                ));
            }
            q.keys.push(key);
            q.scales.push(input.f32()?);
            q.values.extend(input.bytes(n)?.iter().map(|&v| v as i8));
        }
        q.index();
        Ok(Self {
            classes,
            quantized: Some(q),
            ..Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stored(keys: &[u64]) -> Vec<u8> {
        let mut out = Writer::default();
        out.strs(&["a", "b"]);
        out.len(keys.len());
        for &key in keys {
            out.u64(key);
            out.f32(0.5);
            out.0.extend([127, 0x81]);
        }
        out.0
    }

    /// A loaded model finds each of many rows by its key, finds nothing for other keys, writes back
    /// what it read, and refuses keys that do not increase.
    #[test]
    fn loaded_rows_are_found_by_key_and_keys_must_increase() {
        let mut keys: Vec<u64> = (0..5000u64)
            .map(|i| feature(1, &[&i.to_string()]))
            .collect();
        keys.sort_unstable();
        let bytes = stored(&keys);
        let p = Perceptron::read(&mut Reader::new(&bytes)).unwrap();
        let mut scores = Vec::new();
        for &key in &keys {
            p.scores(&[key, key], &mut scores);
            assert_eq!(scores, [127.0, -127.0]);
        }
        p.scores(&[feature(2, &["absent"])], &mut scores);
        assert_eq!(scores, [0.0, 0.0]);
        let mut out = Writer::default();
        p.write(&mut out);
        assert_eq!(out.0, bytes);
        for keys in [[2, 1], [1, 1]] {
            assert!(Perceptron::read(&mut Reader::new(&stored(&keys))).is_err());
        }
        assert!(Perceptron::read(&mut Reader::new(&stored(&[]))).is_ok());
    }
}
