<img src="docs/logo.svg" width="92" alt="DEFLATE streams in two directions">

# miniz_oxide-rattle

Compress and decompress raw DEFLATE and zlib streams with caller-owned buffers as small as one byte.
This **partial port** follows [miniz_oxide 0.9.1](https://crates.io/crates/miniz_oxide/0.9.1).
It preserves history and partial fields between calls. No full input or output buffer is required
for the streaming API.

> **Research preview.** The library and compiler are unaudited. Use controlled inputs only.
> Set a cumulative output limit. Keep decoded bytes provisional until StreamEnd.
> Read [SECURITY.md](SECURITY.md) before use.

| Area | Scope |
|---|---|
| Decoder | Stored, fixed and dynamic blocks, 32 KiB history, overlapping copies, zlib header and Adler-32, bounded output |
| Encoder | Greedy LZ77 with one candidate per hash slot, fixed Huffman codes, Sync and Full flushes, Finish and reset |
| Proved | Seven total Rattle libraries check bit operations, coding tables, tree construction, history, match search, output writes and checksum steps against AnTT models |
| Tested | Rust owns the streaming interface, block transitions, input and output scheduling, dictionary maintenance, flushes and error propagation. End-to-end interoperability is tested. |
| Missing | Dynamic encoding, compression levels, preset dictionaries, gzip, byte-identical output, exact upstream scheduling and status compatibility |

## Quickstart

Use x86-64 Linux, Bazel 9.3.1 and Rust 1.97 with a built
[Rattle checkout](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
beside this repository. From the repository root run

```bash
set -eu
bazel build //...
bazel-bin/example/example
mkdir -p build
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml > build/fixtures
bazel-bin/tests/replay/replay build/fixtures build/encoded
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml -- check < build/encoded
```

Require exit 0 from every command. The example recovers 50 bytes using a three-byte output buffer.
The replay checks upstream streams under 2,640 delivery schedules and 660 local round trips. The
last command reads the output back through upstream Rust. See [comparison coverage](#comparison-coverage).

## Reading a stream

Add `//miniz_oxide:miniz_oxide` as a dependency of a Rattle binary with a Rust entry point.
Use `@miniz_oxide_rattle//miniz_oxide:miniz_oxide` from a separate Bazel module.
The [runnable example](example/src/main.rs) uses the same interface.

```rust
use miniz_oxide::inflate::stream::{inflate, InflateState};
use miniz_oxide::{DataFormat, MZFlush, MZStatus};

let mut decoder = InflateState::with_limit(DataFormat::Raw, 3);
let mut input: &[u8] = &[1, 3, 0, 252, 255, 97, 98, 99];
let mut byte = [0u8; 1];
let mut decoded = Vec::new();
loop {
    let r = inflate(&mut decoder, input, &mut byte, MZFlush::Finish);
    input = &input[r.bytes_consumed..];
    decoded.extend_from_slice(&byte[..r.bytes_written]);
    if r.status.unwrap() == MZStatus::StreamEnd { break; }
}
assert_eq!(decoded, b"abc");
assert!(input.is_empty());
```

The example knows all remaining bytes and uses Finish. When more input may arrive, pass None
and advance by exactly `bytes_consumed`. Deliver exactly `bytes_written` new bytes. A call can make
progress in either direction. Even after the last compressed byte is consumed, more output may remain.
Finish with the unread suffix and repeat Finish until StreamEnd or an error. An error can accompany
a nonempty output prefix.

```mermaid
flowchart LR
    Chunk[Input suffix] --> Bits[Retained bits and prefix]
    Bits --> Block{Block type}
    Block -->|Stored| Copy[Literal bytes]
    Block -->|Fixed or dynamic| Symbol[Canonical code tree]
    Symbol -->|Literal| Copy
    Symbol -->|Length and distance| History[32 KiB rolling history]
    History --> Commit[Bounded byte write]
    Copy --> Commit
    Commit --> History
    Commit --> Caller[Caller output]
    Commit --> Sum[Adler update]
```

| API | Meaning |
|---|---|
| `InflateState::with_limit(format, n)` | Cap the cumulative uncompressed output at n bytes. Use `DataFormat::Raw` or `DataFormat::Zlib`. |
| `InflateState::new(format)` | Use the full u64 count range. Choose a smaller limit for external data. |
| `reset(format)` | Start a new decoder with fresh history and the same cumulative limit. |
| `total_out()`, `adler32()` | Inspect bytes written and the cumulative Adler value. |
| `inflate::decompress_to_vec_with_limit(xs, n)` | Collect the first raw stream into a vector. |
| `inflate::decompress_to_vec_zlib_with_limit(xs, n)` | Collect the first zlib stream and check its trailer. |

The stream API leaves bytes after the first stream unconsumed. The two vector helpers **ignore trailing
bytes**. To require exactly one stream, inspect the consumed count and confirm the source has ended.
Raw DEFLATE does not include a checksum. Zlib decoding checks CMF, FLG, the advertised window and
the big-endian Adler-32 trailer. Preset dictionaries are rejected.

## Writing a stream

Use `deflate::CompressorOxide::new(format)` and `deflate::stream::deflate(&mut state, input, output, mode)`.
The return type is the same `StreamResult` used by the decoder. The encoder retains pending bytes when
the output buffer fills. Hash candidates refer to previously consumed bytes. A match can overlap its
own output. Lookahead stops at the current input boundary. Very small chunks can reduce compression.

| Mode | Action |
|---|---|
| None | Accept more data without forcing a block boundary. |
| Sync | Close an open block, emit an empty stored block and align the next block to a byte. |
| Full | Sync and forget match candidates, so subsequent raw blocks can be decoded independently. The zlib checksum remains cumulative. |
| Finish | Close the stream with a final fixed block and any required trailer. Continue using Finish on retries. |

For Sync and Full, wait for **both** complete consumption of the supplied input and
`state.flush_complete(mode)`. A marker from a prior call can finish before the current input is accepted.
Repeat with the remaining suffix and the same mode, even if that suffix is empty. An already delivered
marker is idempotent until more data or a different mode arrives. Finish reports StreamEnd only after
all bytes are delivered. The encoder's `reset()` preserves the format. The vector helper
`deflate::compress(xs, format)` uses the same encoder.

```mermaid
flowchart LR
    Data[Input chunk] --> Index[Recent three-byte hashes]
    Index --> Match{At least three matching bytes}
    Match -->|Yes| Pair[Length and distance]
    Match -->|No| Literal[Literal]
    Pair --> Fixed[Fixed codes and extra bits]
    Literal --> Fixed
    Fixed --> Bytes[Pending bytes]
    Bytes --> Sink[Caller buffer]
    Flush[Flush or finish] --> Bytes
```

## Status and compatibility

- `Ok(MZStatus::Ok)` permits another call. Repeating a completed Sync or Full can return zero counts.
- `Ok(MZStatus::StreamEnd)` closes this stream.
- `Err(MZError::Buf)` indicates an empty output buffer or an ordinary call with no progress.
  Supply more space or more input as appropriate.
- `Err(MZError::Data)` includes invalid fields, missing input at Finish, impossible distances and bad checksums.
- `Err(MZError::OutputLimit)` stops before writing a byte beyond the decoder limit.
- `Err(MZError::Stream)` includes a Full request to the decoder or switching away from Finish.
  A decoder data or output-limit failure persists until reset.

The streaming API is related to upstream but differs in constructors, errors, supported modes and buffering.
A first Finish with a short output buffer can be retried here. Upstream's direct first-call path has
different failure semantics. The decoder accepts up to 32 distance code lengths and rejects actual
distance symbols 30 and 31. Length symbol 284 with extra value 31 decodes as 258. The encoder always uses
symbol 285 for that length. Do not assume identical handling of malformed or noncanonical encodings
across implementations.

## Formal verification

[Proof notes](SOUNDNESS.md) map each total library to its executable AnTT definition and explain
the trust boundary. For example, `mz_history::emit` commits one byte to the caller's buffer and
the rolling history. Its contract names both resulting byte sequences. It also proves that failure
leaves both unchanged and success increments the total without exceeding the limit.
The Rust driver composes these operations. There is no end-to-end proof of stream acceptance,
round trips, termination across caller retries, or equivalence to another codec.

## Comparison coverage

The [pinned oracle](tests/oracle/src/main.rs) generates 66 deterministic inputs, in raw and zlib
formats at four compression levels each. The 528 first blocks comprise 238 stored, 144 fixed and
146 dynamic blocks. The [linked replay](tests/replay/src/main.rs) tries each under five schedules
including one-byte input and output. It checks counts, bytes, buffer sentinels and checksums.
It also encodes each input and format under five policies. Both upstream vector and upstream stream
readers decode those 660 outputs and two hand-built dynamic streams, for 662 independent readbacks.

Further tests include split repeat codes, repeats exceeding the combined alphabet, incomplete trees,
bad checksums, truncation, trailing data, limit failures, history wrap, reset, consecutive Sync requests
with input, and restarting raw decoding after Full. The tests compare decoded contents. Compressed
bytes and per-call counters can differ by implementation and chunk schedule.

[Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Skill](skills/miniz_oxide-rattle/SKILL.md) ·
[Third-party material](THIRD_PARTY.md) · [GPL-3.0-only](LICENSE)
