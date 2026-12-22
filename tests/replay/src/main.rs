// SPDX-License-Identifier: GPL-3.0-only
//! Linked Linux replay. The input file is generated from synthetic inputs
//! by tests/oracle, and the output file goes back to that separate program.
use miniz_oxide::deflate::{compress, deflate, CompressorOxide};
use miniz_oxide::inflate::{
    decompress_to_vec_with_limit, decompress_to_vec_zlib_with_limit, inflate, InflateState,
};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

fn read<'a>(xs: &mut &'a [u8]) -> &'a [u8] {
    let n = u32::from_le_bytes(xs[..4].try_into().unwrap()) as usize;
    let ans = &xs[4..4 + n];
    *xs = &xs[4 + n..];
    ans
}
fn write(dst: &mut Vec<u8>, xs: &[u8]) {
    dst.extend_from_slice(&(xs.len() as u32).to_le_bytes());
    dst.extend_from_slice(xs);
}

fn decode(format: DataFormat, wire: &[u8], expected: &[u8], step: usize, cap: usize) {
    let mut d = InflateState::with_limit(format, expected.len() as u64);
    let mut buf = vec![0; cap + 2];
    let mut i = 0;
    let mut n = 0;
    loop {
        let end = (i + step).min(wire.len());
        let flush = if end == wire.len() {
            MZFlush::Finish
        } else {
            MZFlush::None
        };
        buf.fill(165);
        let r = inflate(&mut d, &wire[i..end], &mut buf[1..=cap], flush);
        assert!(r.bytes_consumed <= end - i && r.bytes_written <= cap);
        i += r.bytes_consumed;
        let m = r.bytes_written;
        assert_eq!(&buf[1..1 + m], &expected[n..n + m]);
        assert!(buf[0] == 165 && buf[1 + m..].iter().all(|&b| b == 165));
        n += m;
        assert_eq!(d.total_out(), n as u64);
        if r.status.unwrap() == MZStatus::StreamEnd {
            break;
        }
        assert!(m != 0 || r.bytes_consumed != 0);
    }
    assert_eq!((i, n), (wire.len(), expected.len()));
    if format == DataFormat::Zlib {
        assert_eq!(d.adler32().to_be_bytes(), wire[wire.len() - 4..]);
    }
}

fn pump(e: &mut CompressorOxide, src: &[u8], wire: &mut Vec<u8>, cap: usize, mode: MZFlush) {
    let mut i = 0;
    let mut buf = vec![0; cap + 1];
    loop {
        buf.fill(165);
        let r = deflate(e, &src[i..], &mut buf[..cap], mode);
        assert!(r.bytes_consumed <= src.len() - i && r.bytes_written <= cap);
        assert!(buf[r.bytes_written..].iter().all(|&b| b == 165));
        wire.extend_from_slice(&buf[..r.bytes_written]);
        i += r.bytes_consumed;
        let done = r.status.unwrap() == MZStatus::StreamEnd;
        assert_eq!(done, e.flush_complete(MZFlush::Finish));
        if i == src.len() && (mode == MZFlush::None || e.flush_complete(mode)) {
            break;
        }
        assert!(r.bytes_consumed != 0 || r.bytes_written != 0);
    }
}

fn encode(format: DataFormat, src: &[u8], step: usize, cap: usize, mode: MZFlush) -> Vec<u8> {
    let mut e = CompressorOxide::new(format);
    let mut out = Vec::new();
    let mid = src.len() / 2;
    for chunk in src[..mid].chunks(step) {
        pump(&mut e, chunk, &mut out, cap, MZFlush::None);
    }
    if mode != MZFlush::None {
        pump(&mut e, &[], &mut out, cap, mode);
        assert!(out.ends_with(&[0, 0, 255, 255]));
        let before = out.len();
        pump(&mut e, &[], &mut out, cap, mode);
        assert_eq!(out.len(), before);
        let mut d = InflateState::new(format);
        let mut prefix = vec![0; mid + 1];
        let r = inflate(&mut d, &out, &mut prefix, MZFlush::None);
        assert_eq!(
            (r.status, r.bytes_consumed, r.bytes_written),
            (Ok(MZStatus::Ok), before, mid)
        );
        assert_eq!(&prefix[..mid], &src[..mid]);
    }
    let boundary = out.len();
    for chunk in src[mid..].chunks(step) {
        pump(&mut e, chunk, &mut out, cap, MZFlush::None);
    }
    pump(&mut e, &[], &mut out, cap, MZFlush::Finish);
    assert_eq!(e.total_in(), src.len() as u64);
    if mode == MZFlush::Full {
        let end = if format == DataFormat::Zlib {
            out.len() - 4
        } else {
            out.len()
        };
        decode(DataFormat::Raw, &out[boundary..end], &src[mid..], 11, 71);
    }
    let r = deflate(&mut e, &[], &mut [0], MZFlush::Finish);
    assert_eq!(
        (r.bytes_consumed, r.bytes_written, r.status),
        (0, 0, Ok(MZStatus::StreamEnd))
    );
    out
}

fn primitives() {
    for n in 1u16..=32768 {
        let (sym, value, width) = mz_fields::field(true, n).unwrap();
        assert_eq!(mz_codes::distance_code(sym), Some((n - value, width)));
        assert!(value < 1 << width);
    }
    for n in 3u16..=258 {
        let (sym, value, width) = mz_fields::field(false, n).unwrap();
        assert_eq!(mz_codes::length_code(sym), Some((n - value, width)));
        assert!(value < 1 << width);
    }
    assert_eq!(mz_fields::field(false, 258), Some((285, 0, 0)));
    assert_eq!(mz_fields::field(false, 259), None);
    assert_eq!(mz_codes::length_code(286), None);
    assert_eq!(mz_codes::distance_code(30), None);
    assert_eq!(mz_bits::window(120, 1), Some(32768));
    assert_eq!(mz_bits::window(8, 29), Some(256));
    assert_eq!(mz_bits::push(1, 0, 0, 1), None);
    assert_eq!(mz_bits::pop(1, 1, 2), None);
    assert_eq!(mz_huff::repeat_code(&[], 16, 0, 8), None);
    assert_eq!(mz_huff::repeat_code(&[5], 16, 3, 7), Some((5, 6)));
    assert_eq!(mz_huff::repeat_code(&[5], 16, 3, 6), None);
    assert_eq!(mz_huff::repeat_code(&[], 18, 127, 138), Some((0, 138)));
    assert!(mz_tree::build(&[1, 1, 1], 2).is_none());
    assert!(mz_tree::build(&[1], 0).is_none());
    assert!(mz_tree::build(&[2], 2).is_none());
    assert!(mz_tree::build(&[1], 2).is_some());
    assert!(mz_tree::build(&[0], 2).is_some());
    assert!(mz_tree::build(&[1, 1], 1).is_none());
    assert_eq!(mz_tree::build(&[2, 1, 2], 0).unwrap().1, vec![1, 0, 2]);
    let mut h = vec![0u8; 32768];
    h[0] = 42;
    assert_eq!(mz_history::back(&h, 32768, 32768, 32768), Some(42));
    assert_eq!(mz_history::back(&h, 32768, 256, 32768), None);
    assert_eq!(mz_history::back(&h, 1, 32768, 2), None);
    assert_eq!(mz_match::prefix(&[42; 300], &h, 1, 1), 258);
    let mut b = [9; 2];
    assert_eq!(mz_history::emit(&mut h, &mut b, 1, 32768, 32768, 17), None);
    assert_eq!((b, h[0]), ([9; 2], 42));
    assert_eq!(
        mz_history::emit(&mut h, &mut b, 1, 32768, 32769, 17),
        Some(32769)
    );
    assert_eq!((b, h[0]), ([9, 17], 17));
}

fn boundaries() {
    use DataFormat::*;
    let mut e = CompressorOxide::new(Zlib);
    let mut d = InflateState::with_limit(Zlib, 3);
    let mut buf = [0u8; 80];
    assert_eq!(
        deflate(&mut e, b"a", &mut [], MZFlush::Finish).status,
        Err(MZError::Buf)
    );
    assert_eq!(
        inflate(&mut d, b"a", &mut [], MZFlush::Finish).status,
        Err(MZError::Buf)
    );
    assert_eq!(
        inflate(&mut d, &[], &mut buf, MZFlush::None).status,
        Err(MZError::Buf)
    );
    assert_eq!(
        inflate(&mut d, &[], &mut buf, MZFlush::Full).status,
        Err(MZError::Stream)
    );
    let wire = compress(b"test", Zlib).unwrap();
    let r = inflate(&mut d, &wire, &mut buf, MZFlush::Finish);
    assert_eq!((r.bytes_written, r.status), (3, Err(MZError::OutputLimit)));
    assert_eq!(&buf[..3], b"tes");
    assert_eq!(
        inflate(&mut d, &[], &mut buf, MZFlush::Finish).status,
        Err(MZError::OutputLimit)
    );
    e.reset();
    let r = deflate(&mut e, b"abc", &mut buf, MZFlush::Finish);
    assert_eq!(r.status, Ok(MZStatus::StreamEnd));
    assert_eq!(&buf[..r.bytes_written], compress(b"abc", Zlib).unwrap());
    let mut pair = buf[..r.bytes_written].to_vec();
    pair.extend_from_slice(&wire);
    d.reset(Zlib);
    let r = inflate(&mut d, &pair, &mut buf, MZFlush::None);
    assert_eq!(r.status, Ok(MZStatus::StreamEnd));
    assert_eq!(&pair[r.bytes_consumed..], wire);
    assert_eq!(&buf[..r.bytes_written], b"abc");
    let mut checksum = wire.clone();
    *checksum.last_mut().unwrap() ^= 1;
    assert_eq!(
        decompress_to_vec_zlib_with_limit(&checksum, 4),
        Err(MZError::Data)
    );
    for n in 0..wire.len() {
        assert_eq!(
            decompress_to_vec_zlib_with_limit(&wire[..n], 4),
            Err(MZError::Data)
        );
    }
    for bad in [
        &[7u8][..],
        &[1, 1, 0, 1, 0, 9],
        &[3, 2, 0],
        &[253, 255, 255],
    ] {
        assert_eq!(decompress_to_vec_with_limit(bad, 1024), Err(MZError::Data));
    }
    d.reset(Raw);
    let r = inflate(
        &mut d,
        &[1, 3, 0, 252, 255, 1, 2, 3, 7],
        &mut buf,
        MZFlush::None,
    );
    assert_eq!(
        (r.status, r.bytes_consumed, r.bytes_written),
        (Ok(MZStatus::StreamEnd), 8, 3)
    );
    assert_eq!(&buf[..3], &[1, 2, 3]);
    assert!(compress(&[1; 1000], Raw).unwrap().len() < 30);
}

// Independent bit writer for a dynamic block. The two-bit code-length codes
// are 00 for width 0, 01 for width 1, 10 for repeat 16 and 11 for repeat 18.
fn dynamic(literal: bool, bad: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut count = 0;
    let mut field = |v: u8, width: usize| {
        for i in 0..width {
            if count % 8 == 0 {
                bytes.push(0u8);
            }
            *bytes.last_mut().unwrap() |= ((v >> i) & 1) << (count % 8);
            count += 1;
        }
    };
    field(5, 3);
    field(0, 5); // 257 literal/length entries
    field(0, 5); // one distance entry, absent
    field(14, 4); // 18 code-length entries
    for w in [2, 0, 2, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2] {
        field(w, 3);
    }
    // Set symbol 0 to width 1 (or leave it absent), then 255 zeroes.
    field(if literal { 2 } else { 0 }, 2);
    field(0, 2);
    field(0, 2);
    field(1, 2);
    field(0, 2); // repeat previous zero three times, split at bit 80
    field(3, 2);
    field(127, 7); // 138 zeroes
    field(3, 2);
    field(101, 7); // 112 zeroes
    field(2, 2); // symbol 256 end of block, width 1
    if bad {
        field(1, 2);
        field(0, 2); // three widths where only one fits
    } else {
        field(0, 2);
        if literal {
            field(0, 1);
        }
        field(literal as u8, 1);
    }
    bytes
}

fn split_controls(emitted: &mut Vec<u8>) {
    for literal in [false, true] {
        let wire = dynamic(literal, false);
        let expected: &[u8] = if literal { &[0] } else { &[] };
        decode(DataFormat::Raw, &wire, expected, 1, 1);
        write(emitted, &[literal as u8, 0]);
        write(emitted, &wire);
        let invalid = dynamic(literal, true);
        assert_eq!(
            decompress_to_vec_with_limit(&invalid, 8),
            Err(MZError::Data)
        );
    }
    for fmt in [DataFormat::Raw, DataFormat::Zlib] {
        let mut e = CompressorOxide::new(fmt);
        let mut wire = Vec::new();
        let mut plain = Vec::new();
        for chunk in [b"first sync".as_slice(), b"another sync", b"another sync"] {
            pump(&mut e, chunk, &mut wire, 1, MZFlush::Sync);
            plain.extend_from_slice(chunk);
            assert_eq!(e.total_in(), plain.len() as u64);
            let mut d = InflateState::new(fmt);
            let mut buf = vec![0; plain.len() + 1];
            let r = inflate(&mut d, &wire, &mut buf, MZFlush::Sync);
            assert_eq!(
                (r.status, r.bytes_consumed, r.bytes_written),
                (Ok(MZStatus::Ok), wire.len(), plain.len())
            );
            assert_eq!(&buf[..plain.len()], &plain);
        }
        pump(&mut e, b"finish", &mut wire, 1, MZFlush::Finish);
        plain.extend_from_slice(b"finish");
        decode(fmt, &wire, &plain, 1, 1);
    }
}

fn main() {
    primitives();
    boundaries();
    let input = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let mut xs = input.as_slice();
    let mut emitted = Vec::new();
    let mut cases = 0;
    let mut block_types = [0usize; 3];
    let mut traces = 0;
    let mut encodes = 0;
    while !xs.is_empty() {
        let meta = read(&mut xs);
        let plain = read(&mut xs);
        let zlib = meta[1] != 0;
        let fmt = if zlib {
            DataFormat::Zlib
        } else {
            DataFormat::Raw
        };
        assert_eq!((meta[0] as usize, zlib), (cases / 2, cases % 2 == 1));
        for _ in 0..4 {
            let wire = read(&mut xs);
            block_types[((wire[if zlib { 2 } else { 0 }] >> 1) & 3) as usize] += 1;
            for (step, cap) in [(1, 1), (2, 11), (5, 3), (61, 1024), (wire.len(), 97)] {
                decode(fmt, wire, plain, step, cap);
                traces += 1;
            }
        }
        for (step, cap, flush) in [
            (1, 1, MZFlush::None),
            (7, 3, MZFlush::Sync),
            (257, 1, MZFlush::Full),
            (32768, 4096, MZFlush::None),
            (0, 0, MZFlush::Finish),
        ] {
            let packed = if step == 0 {
                compress(plain, fmt).unwrap()
            } else {
                encode(fmt, plain, step, cap, flush)
            };
            decode(fmt, &packed, plain, 23, 107);
            write(&mut emitted, meta);
            write(&mut emitted, &packed);
            encodes += 1;
        }
        cases += 1;
    }
    assert_eq!(cases, 132);
    split_controls(&mut emitted);
    assert!(block_types.iter().all(|&n| n > 0));
    std::fs::write(std::env::args().nth(2).unwrap(), emitted).unwrap();
    println!(
        "two hand-built dynamic streams, two rejected repeats, consecutive Sync inputs passed"
    );
    println!("first blocks (stored, fixed, dynamic) {block_types:?}");
    println!("upstream decode schedules: {traces} passed, 0 failed");
    println!("local stream round trips: {encodes} passed, 0 failed");
}
