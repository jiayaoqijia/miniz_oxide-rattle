# Proof boundary

Seven library targets are total Rattle with AnTT contracts. Each computes a precise result against a
separate model. The contracts apply to individual operations on the supplied buffers and numbers.
The Rust stream implementation calls these libraries. It has end-to-end tests and no stream-level
correctness proof.

## Models

| Library | Checked behavior |
|---|---|
| [mz_bits](mz_bits/specs/Lib.antt) | Append a field of up to 16 bits to a low-bit-first register. Take a field by remainder and division. Reject stale high bits and excess widths. Check CMF, FLG, advertised window and stored-block length complement. |
| [mz_codes](mz_codes/specs/Lib.antt) | Return RFC literal/length and distance bases and extra widths, reject reserved length/distance indexes and assign fixed canonical codes. The complete fixed tree includes unused leaves 286 and 287. |
| [mz_fields](mz_fields/specs/Lib.antt) | Select length or distance tokens by descending base. Parse the dynamic three-count field, proving bounds for all three counts. |
| [mz_huff](mz_huff/specs/Lib.antt) | Check the next code-space count, advance a prefix by one bit, map the code-length order, decode a repeated width and check its combined bound. |
| [mz_tree](mz_tree/specs/Lib.antt) | Construct symbol order and width counts by scanning each band in index order. Apply the complete-tree, end-symbol, singleton and empty-distance policies. |
| [mz_history](mz_history/specs/Lib.antt) | Update Adler residues, read an in-window distance, commit to both a history slot and an output slot, or leave both buffers unchanged on failure. |
| [mz_match](mz_match/specs/Lib.antt) | Return the matching length for one candidate by comparing input to the periodic suffix of the history, bounded by the input and 258 bytes. |

The models use natural numbers for unsigned values and lists for slices. The specifications refer to
[RFC 1950 section 2.2](https://www.rfc-editor.org/rfc/rfc1950.txt) and
[RFC 1951 sections 3.1–3.2](https://www.rfc-editor.org/rfc/rfc1951.txt). They describe the selected
wire rules. No mechanized derivation from the RFCs is claimed.

## Three checks in detail

1. A canonical tree starts with one free prefix. At each depth it has twice as many child slots.
   Placing n leaves consumes n slots and rejects an overfull level. The remaining slots describe the
   next frontier. Width zero is absent. A nonempty code-length alphabet must be complete. Literal
   alphabets must include symbol 256. A single one-bit code is permitted for the data alphabets and
   an empty distance alphabet is permitted for literal-only blocks. The prefix step doubles the rank
   and adds the next bit. Below the leaf count it returns that rank. Otherwise it subtracts the count
   for the next level. Rust stores the current rank and offset between calls.
2. Given a valid distance d and an existing history, the byte at position n of a potential match
   comes from history slot `(used - d + n % d) % 32768`. The matcher compares this sequence until
   mismatch, the end of available input or the 258-byte limit. This permits overlapping matches.
   Selecting a candidate in the hash index is Rust logic. No optimal compression claim is made.
3. An emission requires a history of exactly 32,768 bytes, a valid destination index and remaining
   output credit. Its contract specifies both arrays with a single changed slot, and a total of
   `used + 1`. Failure is atomic for both arrays. A back-reference checks the cumulative count,
   advertised window and physical capacity. A caller inventing the count or history can invalidate
   its meaning as earlier stream output. The driver supplies this provenance.

## Outside the proofs

The [Rust reader](miniz_oxide/src/inflate.rs) and [writer](miniz_oxide/src/deflate.rs) own input
scheduling, header and block sequencing, partial states, tree selection, pending output, history
initialization and maintenance, end detection, checksum comparison, resets and error handling.
The writer selects greedy hash candidates, reverses canonical code bits for wire order and chooses
block boundaries. The aggregate output limit relies on the reader passing the previous total into
each emission. These are tested properties of the integrated program. The comparison harness,
example, convenience functions and upstream crate are also outside the Rattle proofs.

The two independent directions run on synthetic data. The [oracle](tests/oracle/src/main.rs)
generates raw and wrapped streams with miniz_oxide 0.9.1. The [replay](tests/replay/src/main.rs)
decodes them, writes independently compressed streams and adds two hand-assembled dynamic blocks.
The pinned oracle decodes this result with both whole-vector and caller-buffer interfaces.
Passing covers those fixtures. It does not show universal agreement on corrupt streams, a maximum
work factor, a byte-for-byte encoder match, or round-trip equivalence for all input schedules.

Assumptions include x86-64 Linux and the trusted portions of the
[Rattle toolchain](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md).
Resource exhaustion, target code generation and runtime failure remain outside these contracts.
