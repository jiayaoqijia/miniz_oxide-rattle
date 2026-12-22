// SPDX-License-Identifier: GPL-3.0-only
//! Incremental decoding. The only retained compressed input is a partial
//! bit field or the prefix rank of a partially read Huffman symbol.
use crate::{
    collect, report, Checksum, DataFormat, MZError, MZFlush, MZResult, MZStatus, Register,
    StreamResult,
};

#[derive(Default)]
struct Tree {
    counts: Vec<u16>,
    symbols: Vec<u16>,
    depth: usize,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Alphabet {
    Lengths,
    Literals,
    Distances,
}

impl Tree {
    fn build(widths: &[u8], alphabet: Alphabet) -> Result<Self, MZError> {
        let (counts, symbols, depth) =
            mz_tree::build(widths, alphabet as u8).ok_or(MZError::Data)?;
        Ok(Self {
            counts,
            symbols,
            depth: depth as usize,
        })
    }
}

#[derive(Default)]
struct Prefix {
    depth: usize,
    offset: usize,
    rank: u16,
}

struct Input<'a> {
    src: &'a [u8],
    pos: usize,
}
impl Input<'_> {
    fn field(&mut self, reg: &mut Register, width: u8) -> Result<Option<u16>, MZError> {
        while reg.count < width {
            let Some(&b) = self.src.get(self.pos) else {
                return Ok(None);
            };
            reg.push(b.into(), 8)?;
            self.pos += 1;
        }
        reg.pop(width).map(Some)
    }

    fn symbol(
        &mut self,
        reg: &mut Register,
        cur: &mut Prefix,
        tree: &Tree,
    ) -> Result<Option<u16>, MZError> {
        while cur.depth < tree.depth {
            let Some(bit) = self.field(reg, 1)? else {
                return Ok(None);
            };
            cur.depth += 1;
            let count = tree.counts[cur.depth];
            let (leaf, rank) = mz_huff::symbol(cur.rank, bit as u8, count).ok_or(MZError::Data)?;
            if leaf {
                let symbol = *tree
                    .symbols
                    .get(cur.offset + rank as usize)
                    .ok_or(MZError::Data)?;
                *cur = Prefix::default();
                return Ok(Some(symbol));
            }
            cur.offset += count as usize;
            cur.rank = rank;
        }
        Err(MZError::Data)
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Header,
    Block,
    StoredLen,
    Complement(u16),
    Stored(u16),
    Counts,
    Widths(usize),
    Lengths,
    Repeat(u16),
    Codes,
    Literal(u8),
    Length(u16),
    Distance(u16),
    Extra(u16, u16),
    Copy(u16, u16),
    Trailer(u8, u32),
    Done,
    Failed(MZError),
}

pub struct InflateState {
    format: DataFormat,
    phase: Phase,
    bits: Register,
    prefix: Prefix,
    last: bool,
    literal: Tree,
    distance: Tree,
    lengths: Tree,
    hlit: usize,
    hdist: usize,
    hclen: usize,
    order: [u8; 19],
    widths: Vec<u8>,
    history: Vec<u8>,
    window: u64,
    used: u64,
    limit: u64,
    checksum: Checksum,
    finishing: bool,
}

impl InflateState {
    pub fn new(format: DataFormat) -> Self {
        Self::with_limit(format, u64::MAX)
    }

    pub fn with_limit(format: DataFormat, limit: u64) -> Self {
        let phase = if format == DataFormat::Zlib {
            Phase::Header
        } else {
            Phase::Block
        };
        Self {
            format,
            phase,
            bits: Register::default(),
            prefix: Prefix::default(),
            last: false,
            literal: Tree::default(),
            distance: Tree::default(),
            lengths: Tree::default(),
            hlit: 0,
            hdist: 0,
            hclen: 0,
            order: [0; 19],
            widths: Vec::new(),
            history: vec![0; 32768],
            window: 32768,
            used: 0,
            limit,
            checksum: Checksum(1, 0),
            finishing: false,
        }
    }

    pub fn reset(&mut self, format: DataFormat) {
        *self = Self::with_limit(format, self.limit);
    }
    pub fn total_out(&self) -> u64 {
        self.used
    }
    pub fn adler32(&self) -> u32 {
        self.checksum.value()
    }

    fn end_block(&mut self) -> Phase {
        if !self.last {
            return Phase::Block;
        }
        // A completed field retains fewer than eight live bits. Padding
        // belongs to this stream, subsequent bytes belong to its caller.
        self.bits = Register::default();
        if self.format == DataFormat::Zlib {
            Phase::Trailer(0, 0)
        } else {
            Phase::Done
        }
    }

    fn emit(&mut self, dst: &mut [u8], pos: &mut usize, c: u8) -> Result<(), MZError> {
        self.used = mz_history::emit(&mut self.history, dst, *pos, self.used, self.limit, c)
            .ok_or(MZError::OutputLimit)?;
        self.checksum.add(c);
        *pos += 1;
        Ok(())
    }

    fn drive(&mut self, input: &mut Input<'_>, out: &mut [u8], n: &mut usize) -> MZResult {
        use Phase::*;
        macro_rules! need {
            ($operation:expr) => {
                match $operation? {
                    Some(v) => v,
                    None if self.finishing => return Err(MZError::Data),
                    None => return Ok(MZStatus::Ok),
                }
            };
        }
        macro_rules! field {
            ($w:expr) => {
                need!(input.field(&mut self.bits, $w))
            };
        }
        macro_rules! symbol {
            ($tree:ident) => {
                need!(input.symbol(&mut self.bits, &mut self.prefix, &self.$tree))
            };
        }
        loop {
            self.phase = match self.phase {
                Header => {
                    let [cmf, flg] = field!(16).to_le_bytes();
                    self.window = mz_bits::window(cmf, flg).ok_or(MZError::Data)?;
                    Block
                }
                Block => {
                    let header = field!(3);
                    self.last = header & 1 != 0;
                    match header >> 1 {
                        0 => {
                            self.bits = Register::default();
                            StoredLen
                        }
                        1 => {
                            let mut widths = [0; 288];
                            for (sym, w) in widths.iter_mut().enumerate() {
                                *w = mz_codes::fixed(sym as u16).ok_or(MZError::Stream)?.1;
                            }
                            self.literal = Tree::build(&widths, Alphabet::Literals)?;
                            self.distance = Tree::build(&[5; 32], Alphabet::Distances)?;
                            Codes
                        }
                        2 => Counts,
                        _ => return Err(MZError::Data),
                    }
                }
                StoredLen => Complement(field!(16)),
                Complement(len) => {
                    if !mz_bits::stored(len, field!(16)) {
                        return Err(MZError::Data);
                    }
                    Stored(len)
                }
                Stored(0) => self.end_block(),
                Stored(left) => {
                    if *n == out.len() {
                        return Ok(MZStatus::Ok);
                    }
                    let b = field!(8);
                    self.emit(out, n, b as u8)?;
                    Stored(left - 1)
                }
                Counts => {
                    (self.hlit, self.hdist, self.hclen) =
                        mz_fields::counts(field!(14)).ok_or(MZError::Data)?;
                    self.order.fill(0);
                    self.widths.clear();
                    Widths(0)
                }
                Widths(i) => {
                    let j = mz_huff::index(i).ok_or(MZError::Data)?;
                    self.order[j] = field!(3) as u8;
                    if i + 1 < self.hclen {
                        Widths(i + 1)
                    } else {
                        self.lengths = Tree::build(&self.order, Alphabet::Lengths)?;
                        Lengths
                    }
                }
                Lengths => Repeat(symbol!(lengths)),
                Repeat(k) => {
                    let bits = match k {
                        16 => 2,
                        17 => 3,
                        18 => 7,
                        _ => 0,
                    };
                    let value = field!(bits);
                    let total = self.hlit + self.hdist;
                    let (w, count) =
                        mz_huff::repeat_code(&self.widths, k, value, total).ok_or(MZError::Data)?;
                    self.widths.resize(self.widths.len() + count, w);
                    if self.widths.len() == total {
                        self.literal = Tree::build(&self.widths[..self.hlit], Alphabet::Literals)?;
                        self.distance =
                            Tree::build(&self.widths[self.hlit..], Alphabet::Distances)?;
                        Codes
                    } else {
                        Lengths
                    }
                }
                Codes => match symbol!(literal) {
                    k @ 0..=255 => Literal(k as u8),
                    256 => self.end_block(),
                    k => Length(k),
                },
                Literal(c) => {
                    if *n == out.len() {
                        return Ok(MZStatus::Ok);
                    }
                    self.emit(out, n, c)?;
                    Codes
                }
                Length(k) => {
                    let (base, bits) = mz_codes::length_code(k).ok_or(MZError::Data)?;
                    Distance(base + field!(bits))
                }
                Distance(len) => Extra(len, symbol!(distance)),
                Extra(len, k) => {
                    let (base, bits) = mz_codes::distance_code(k).ok_or(MZError::Data)?;
                    Copy(len, base + field!(bits))
                }
                Copy(left, d) => {
                    if *n == out.len() {
                        return Ok(MZStatus::Ok);
                    }
                    let b = mz_history::back(&self.history, self.used, self.window, d)
                        .ok_or(MZError::Data)?;
                    self.emit(out, n, b)?;
                    if left == 1 {
                        Codes
                    } else {
                        Copy(left - 1, d)
                    }
                }
                Trailer(i, acc) => {
                    let value = (acc << 8) | field!(8) as u32;
                    if i < 3 {
                        Trailer(i + 1, value)
                    } else {
                        if value != self.adler32() {
                            return Err(MZError::Data);
                        }
                        Done
                    }
                }
                Done => return Ok(MZStatus::StreamEnd),
                Failed(e) => return Err(e),
            };
        }
    }
}

/// Finish declares that no bytes follow this input. Continue with Finish
/// and the unconsumed suffix until StreamEnd or an error.
pub fn inflate(
    state: &mut InflateState,
    src: &[u8],
    out: &mut [u8],
    flush: MZFlush,
) -> StreamResult {
    if let Phase::Failed(e) = state.phase {
        return report(0, 0, Err(e));
    }
    if flush == MZFlush::Full || (state.finishing && flush != MZFlush::Finish) {
        return report(0, 0, Err(MZError::Stream));
    }
    if out.is_empty() {
        return report(0, 0, Err(MZError::Buf));
    }
    state.finishing |= flush == MZFlush::Finish;
    let mut input = Input { src, pos: 0 };
    let mut n = 0;
    let mut status = state.drive(&mut input, out, &mut n);
    if let Err(e) = status {
        state.phase = Phase::Failed(e);
    }
    if status == Ok(MZStatus::Ok) && input.pos == 0 && n == 0 {
        status = Err(MZError::Buf);
    }
    report(input.pos, n, status)
}

pub mod stream {
    pub use super::{inflate, InflateState};
}

pub fn decompress_to_vec_with_limit(input: &[u8], limit: usize) -> Result<Vec<u8>, MZError> {
    let mut s = InflateState::with_limit(DataFormat::Raw, limit as u64);
    collect(input, |xs, out| inflate(&mut s, xs, out, MZFlush::Finish))
}

pub fn decompress_to_vec_zlib_with_limit(input: &[u8], limit: usize) -> Result<Vec<u8>, MZError> {
    let mut s = InflateState::with_limit(DataFormat::Zlib, limit as u64);
    collect(input, |xs, out| inflate(&mut s, xs, out, MZFlush::Finish))
}
