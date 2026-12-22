// SPDX-License-Identifier: GPL-3.0-only
//! Caller-buffer streams with total Rattle primitives and a tested Rust driver.
//! A stream consumes only the reported prefix. Supply the unconsumed suffix
//! on the next call. Discard provisional output if a later error occurs.
#![forbid(unsafe_code)]

pub mod deflate;
pub mod inflate;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DataFormat {
    Raw,
    Zlib,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MZFlush {
    None,
    Sync,
    Full,
    Finish,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MZStatus {
    Ok,
    StreamEnd,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MZError {
    Data,
    Stream,
    Buf,
    OutputLimit,
}

pub type MZResult = Result<MZStatus, MZError>;

#[must_use]
#[derive(Debug)]
pub struct StreamResult {
    pub bytes_consumed: usize,
    pub bytes_written: usize,
    pub status: MZResult,
}

fn report(i: usize, n: usize, status: MZResult) -> StreamResult {
    StreamResult {
        bytes_consumed: i,
        bytes_written: n,
        status,
    }
}

#[derive(Default)]
struct Register {
    bits: u64,
    count: u8,
}
impl Register {
    fn push(&mut self, field: u16, width: u8) -> Result<(), MZError> {
        self.bits = mz_bits::push(self.bits, self.count, field, width).ok_or(MZError::Stream)?;
        self.count += width;
        Ok(())
    }

    fn pop(&mut self, width: u8) -> Result<u16, MZError> {
        let (v, next) = mz_bits::pop(self.bits, self.count, width).ok_or(MZError::Stream)?;
        self.count -= width;
        self.bits = next;
        Ok(v as u16)
    }
}

struct Checksum(u16, u16);
impl Checksum {
    fn add(&mut self, c: u8) {
        (self.0, self.1) = mz_history::adler(self.0, self.1, c);
    }
    fn value(&self) -> u32 {
        self.0 as u32 + ((self.1 as u32) << 16)
    }
}

fn collect(
    input: &[u8],
    mut call: impl FnMut(&[u8], &mut [u8]) -> StreamResult,
) -> Result<Vec<u8>, MZError> {
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    let mut i = 0;
    loop {
        let result = call(&input[i..], &mut buf);
        let status = result.status?;
        i += result.bytes_consumed;
        out.extend_from_slice(&buf[..result.bytes_written]);
        if status == MZStatus::StreamEnd {
            return Ok(out);
        }
        if result.bytes_consumed == 0 && result.bytes_written == 0 {
            return Err(MZError::Buf);
        }
    }
}
