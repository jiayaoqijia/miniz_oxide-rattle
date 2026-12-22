// SPDX-License-Identifier: GPL-3.0-only
use miniz_oxide::deflate::compress;
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

fn main() {
    let plain = b"history repeats. history repeats. history repeats.";
    let compressed = compress(plain, DataFormat::Zlib).unwrap();
    let mut decoder = InflateState::with_limit(DataFormat::Zlib, plain.len() as u64);
    let mut bytes = Vec::new();
    let mut input = compressed.as_slice();
    let mut buf = [0u8; 3];
    loop {
        let result = inflate(&mut decoder, input, &mut buf, MZFlush::Finish);
        input = &input[result.bytes_consumed..];
        bytes.extend_from_slice(&buf[..result.bytes_written]);
        if result.status.unwrap() == MZStatus::StreamEnd {
            break;
        }
    }
    assert_eq!(bytes, plain);
    assert!(input.is_empty());
    println!(
        "{} compressed bytes, {} output bytes in a three-byte buffer",
        compressed.len(),
        bytes.len()
    );
}
