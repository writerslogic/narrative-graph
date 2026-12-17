//! The parser model's binary layout: little-endian integers and length-prefixed UTF-8 strings,
//! read with every length checked against the bytes that remain.

use crate::error::{NarrativeGraphError, Result};

#[derive(Default)]
pub(super) struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub fn len(&mut self, value: usize) {
        self.u32(u32::try_from(value).expect("model sections hold fewer than 2^32 items"));
    }

    pub fn str(&mut self, value: &str) {
        self.len(value.len());
        self.0.extend_from_slice(value.as_bytes());
    }

    pub fn strs<S: AsRef<str>>(&mut self, values: &[S]) {
        self.len(values.len());
        for value in values {
            self.str(value.as_ref());
        }
    }
}

pub(super) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

fn invalid(what: &'static str) -> NarrativeGraphError {
    NarrativeGraphError::InvalidParserModel(what)
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| invalid("truncated"))?;
        let slice = &self.bytes[self.at..end];
        self.at = end;
        Ok(slice)
    }

    pub fn bytes(&mut self, count: usize) -> Result<&'a [u8]> {
        self.take(count)
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }

    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }

    pub fn f32(&mut self) -> Result<f32> {
        let value = f32::from_le_bytes(self.take(4)?.try_into().expect("4 bytes"));
        value
            .is_finite()
            .then_some(value)
            .ok_or_else(|| invalid("non-finite weight"))
    }

    /// A count of items each at least `item_bytes` long, refused when the remaining bytes cannot
    /// hold them, so that a corrupt count cannot force a large allocation.
    pub fn len(&mut self, item_bytes: usize) -> Result<usize> {
        let count = self.u32()? as usize;
        let remaining = self.bytes.len() - self.at;
        if count.saturating_mul(item_bytes.max(1)) > remaining {
            return Err(invalid("count exceeds the model's size"));
        }
        Ok(count)
    }

    pub fn str(&mut self) -> Result<String> {
        let length = self.len(1)?;
        let bytes = self.take(length)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|_| invalid("string is not UTF-8"))
    }

    pub fn strs(&mut self) -> Result<Vec<String>> {
        let count = self.len(4)?;
        (0..count).map(|_| self.str()).collect()
    }

    pub fn finish(&self) -> Result<()> {
        (self.at == self.bytes.len())
            .then_some(())
            .ok_or_else(|| invalid("trailing bytes"))
    }
}
