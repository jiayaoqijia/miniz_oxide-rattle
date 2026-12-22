# Security

Research preview for controlled inputs on x86-64 Linux. No independent audit. Do not rely on it as a
production decompressor or a security boundary. No filesystem access, path policy, archive handling or
authentication is provided by this codec.

- Set a total output limit before decoding, even when handing out only a few bytes at a time. Limit
  input bytes, CPU time and concurrent streams separately. A stream can contain many empty blocks or
  costly code trees. Small compressed input can expand into large output.
- Output is provisional until StreamEnd. A zlib checksum or stream error can arrive after many valid
  bytes have been returned. Discard the entire result on error when integrity matters. Adler-32 detects
  some accidental corruption. It provides no authenticity. Raw DEFLATE has no checksum.
- Keep the unread input suffix across calls. Use Finish only when the remaining bytes really are the last.
  Check counters even when the call fails. Stop on errors. Reset before reusing a failed stream. Decide
  explicitly whether to permit trailing bytes. The convenience functions decode the first stream.
- Resetting the encoder or decoder starts a fresh state. Full flush prevents references to preceding data.
  Neither operation promises secure memory erasure. Keep secrets and attacker-controlled bytes in separate
  compression contexts.
- The proofs describe individual Rattle routines. Rust owns the actual stream phases, history lifetime,
  input/output scheduling, error propagation and checksum comparison. The state composition and resource
  limits of a process require separate review.

For a suspected vulnerability use [private reporting](https://github.com/jiayaoqijia/miniz_oxide-rattle/security/advisories/new)
where available or contact the maintainer privately. Send a small synthetic reproduction with the exact
revision, input and output chunk sizes, flush calls, configured limit and expected behavior. Keep real data,
secrets and identifying details out of reports.
