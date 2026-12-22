// SPDX-License-Identifier: GPL-3.0-only
//! Incremental LZ77 and fixed Huffman blocks. Bounded lookahead within
//! each call means changing the input schedule can change the encoding.
use crate::{
    collect, report, Checksum, DataFormat, MZError, MZFlush, MZResult, MZStatus, Register,
    StreamResult,
};
use std::collections::VecDeque;

pub struct CompressorOxide {
    format: DataFormat,
    bits: Register,
    pending: VecDeque<u8>,
    open: bool,
    flushed: MZFlush,
    finishing: bool,
    checksum: Checksum,
    history: Vec<u8>,
    recent: Vec<u64>,
    used: u64,
}

impl CompressorOxide {
    pub fn new(format: DataFormat) -> Self {
        let mut pending = VecDeque::new();
        if format == DataFormat::Zlib {
            pending.extend([120, 1]);
        }
        Self {
            format,
            bits: Register::default(),
            pending,
            open: false,
            flushed: MZFlush::None,
            finishing: false,
            checksum: Checksum(1, 0),
            history: vec![0; 32768],
            recent: vec![0; 8192],
            used: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.format);
    }
    pub fn total_in(&self) -> u64 {
        self.used
    }
    pub fn adler32(&self) -> u32 {
        self.checksum.value()
    }

    /// True once the requested marker has been delivered to the caller.
    pub fn flush_complete(&self, mode: MZFlush) -> bool {
        self.pending.is_empty() && self.flushed == mode && mode != MZFlush::None
    }

    fn write(&mut self, v: u16, width: u8) -> Result<(), MZError> {
        self.bits.push(v, width)?;
        while self.bits.count >= 8 {
            self.pending.push_back(self.bits.pop(8)? as u8);
        }
        Ok(())
    }
    fn align(&mut self) -> Result<(), MZError> {
        if self.bits.count > 0 {
            self.write(0, 8 - self.bits.count)?;
        }
        Ok(())
    }
    fn canonical(&mut self, code: u16, width: u8) -> Result<(), MZError> {
        self.write(code.reverse_bits() >> (16 - width), width)
    }
    fn fixed(&mut self, symbol: u16) -> Result<(), MZError> {
        let (code, width) = mz_codes::fixed(symbol).ok_or(MZError::Stream)?;
        self.canonical(code, width)
    }

    fn hash(xs: &[u8]) -> usize {
        (xs[0] as usize * 257 + xs[1] as usize * 31 + xs[2] as usize) % 8192
    }

    fn token(&mut self, src: &[u8]) -> Result<usize, MZError> {
        if !self.open {
            self.write(2, 3)?; // non-final fixed block
            self.open = true;
        }
        self.flushed = MZFlush::None;
        let mut distance = 0;
        let mut len = 0;
        if src.len() >= 3 {
            let previous = self.recent[Self::hash(src)];
            if previous > 0 {
                let d = self.used - (previous - 1);
                if d <= 32768 {
                    distance = d as u16;
                    len = mz_match::prefix(src, &self.history, self.used, distance);
                }
            }
        }
        if len >= 3 {
            let (sym, extra, w) = mz_fields::field(false, len as u16).ok_or(MZError::Stream)?;
            self.fixed(sym)?;
            self.write(extra, w)?;
            let (sym, extra, w) = mz_fields::field(true, distance).ok_or(MZError::Stream)?;
            self.canonical(sym, 5)?;
            self.write(extra, w)?;
        } else {
            self.fixed(src[0].into())?;
            len = 1;
        }
        for j in 0..len {
            if src.len() - j >= 3 {
                self.recent[Self::hash(&src[j..])] = self.used + 1;
            }
            self.history[(self.used % 32768) as usize] = src[j];
            self.checksum.add(src[j]);
            self.used += 1;
        }
        Ok(len)
    }

    fn marker(&mut self, flush: MZFlush) -> Result<(), MZError> {
        if self.open {
            self.fixed(256)?;
            self.open = false;
        }
        if flush == MZFlush::Finish {
            self.write(3, 3)?; // final empty fixed block
            self.fixed(256)?;
            self.align()?;
            if self.format == DataFormat::Zlib {
                self.pending.extend(self.checksum.value().to_be_bytes());
            }
        } else {
            self.write(0, 3)?; // empty stored block aligns the following data
            self.align()?;
            self.pending.extend([0, 0, 255, 255]);
            if flush == MZFlush::Full {
                self.recent.fill(0);
            }
        }
        self.flushed = flush;
        Ok(())
    }

    fn drive(
        &mut self,
        src: &[u8],
        out: &mut [u8],
        flush: MZFlush,
        i: &mut usize,
        n: &mut usize,
    ) -> MZResult {
        loop {
            while *n < out.len() {
                let Some(b) = self.pending.pop_front() else {
                    break;
                };
                out[*n] = b;
                *n += 1;
            }
            if self.flush_complete(MZFlush::Finish) {
                return Ok(MZStatus::StreamEnd);
            }
            if *n == out.len() {
                return Ok(MZStatus::Ok);
            }
            if *i < src.len() {
                *i += self.token(&src[*i..])?;
            } else if flush != MZFlush::None && self.flushed != flush {
                self.marker(flush)?;
            } else {
                return Ok(MZStatus::Ok);
            }
        }
    }
}

pub fn deflate(
    state: &mut CompressorOxide,
    src: &[u8],
    out: &mut [u8],
    flush: MZFlush,
) -> StreamResult {
    if out.is_empty() {
        return report(0, 0, Err(MZError::Buf));
    }
    if (state.finishing && flush != MZFlush::Finish)
        || (state.flushed == MZFlush::Finish && !src.is_empty())
        || state.used.checked_add(src.len() as u64).is_none()
    {
        return report(0, 0, Err(MZError::Stream));
    }
    state.finishing |= flush == MZFlush::Finish;
    let (mut i, mut n) = (0, 0);
    let mut status = state.drive(src, out, flush, &mut i, &mut n);
    if status == Ok(MZStatus::Ok) && i == 0 && n == 0 && flush == MZFlush::None {
        status = Err(MZError::Buf);
    }
    report(i, n, status)
}

pub mod stream {
    pub use super::deflate;
}
pub mod core {
    pub use super::CompressorOxide;
}

/// Use the streaming encoder with its single fixed-Huffman policy.
pub fn compress(input: &[u8], format: DataFormat) -> Result<Vec<u8>, MZError> {
    let mut state = CompressorOxide::new(format);
    collect(input, |x, dst| deflate(&mut state, x, dst, MZFlush::Finish))
}
