// SPDX-License-Identifier: GPL-3.0-only
//! Generate and verify independent synthetic streams with miniz_oxide 0.9.1.
use miniz_oxide::deflate::{compress_to_vec, compress_to_vec_zlib};
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::inflate::{decompress_to_vec, decompress_to_vec_zlib};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};
use std::io::{self, BufRead, Write};

fn read(r: &mut impl io::Read) -> io::Result<Vec<u8>> {
    let mut n = [0; 4];
    r.read_exact(&mut n)?;
    let mut bytes = vec![0; u32::from_le_bytes(n) as usize];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn write(w: &mut impl Write, x: &[u8]) -> io::Result<()> {
    w.write_all(&(x.len() as u32).to_le_bytes())?;
    w.write_all(x)
}

fn samples() -> Vec<Vec<u8>> {
    let mut cases = vec![
        vec![],
        vec![0],
        b"abc".to_vec(),
        (0..=255).collect(),
        vec![255; 110_000],
        b"the quick brown fox jumps over the lazy dog. ".repeat(2000),
    ];
    let mut x = 5u32;
    for n in [
        2usize, 3, 4, 7, 15, 16, 31, 127, 255, 257, 258, 259, 1024, 4097, 32767, 32768, 32769,
        65535, 65536, 65537,
    ] {
        let buf: Vec<_> = (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect();
        cases.push(buf.clone());
        cases.push(buf.iter().map(|x| x & 7).collect());
        cases.push((0..n).map(|i| (i % 251) as u8).collect());
    }
    cases
}

fn main() -> io::Result<()> {
    let cases = samples();
    if std::env::args().nth(1).as_deref() == Some("check") {
        let mut r = io::BufReader::new(io::stdin().lock());
        let mut count = 0;
        while !r.fill_buf()?.is_empty() {
            let meta = read(&mut r)?;
            let wire = read(&mut r)?;
            let expected = &cases[meta[0] as usize];
            let raw = meta[1] == 0;
            let got = if raw {
                decompress_to_vec(&wire)
            } else {
                decompress_to_vec_zlib(&wire)
            };
            assert_eq!(&got.unwrap(), expected, "case {meta:?}");
            let format = if raw {
                DataFormat::Raw
            } else {
                DataFormat::Zlib
            };
            let mut s = InflateState::new_boxed(format);
            let (mut i, mut n) = (0, 0);
            let mut buf = [0u8; 79];
            loop {
                let end = (i + 193).min(wire.len());
                let a = inflate(&mut s, &wire[i..end], &mut buf, MZFlush::None);
                i += a.bytes_consumed;
                assert_eq!(&buf[..a.bytes_written], &expected[n..n + a.bytes_written]);
                n += a.bytes_written;
                if a.status.unwrap() == MZStatus::StreamEnd {
                    break;
                }
                assert_ne!((a.bytes_consumed, a.bytes_written), (0, 0));
            }
            assert_eq!((i, n), (wire.len(), expected.len()));
            count += 1;
        }
        assert_eq!(count, cases.len() * 2 * 5 + 2);
        println!("upstream vector and stream readback: {count} passed, 0 failed");
    } else {
        let mut w = io::BufWriter::new(io::stdout().lock());
        for (i, data) in cases.iter().enumerate() {
            for zlib in [false, true] {
                write(&mut w, &[i as u8, zlib as u8])?;
                write(&mut w, data)?;
                for level in [0u8, 1, 6, 10] {
                    let wire = if zlib {
                        compress_to_vec_zlib(data, level)
                    } else {
                        compress_to_vec(data, level)
                    };
                    write(&mut w, &wire)?;
                }
            }
        }
        w.flush()?;
    }
    Ok(())
}
