---
name: miniz_oxide-rattle
description: Use the Rattle DEFLATE primitives or the Rust streaming adapter with caller buffers, explicit expansion bounds, raw and zlib formats, incremental compression and flush control.
license: GPL-3.0-only
---

# DEFLATE and zlib streams

Read the [profile](../../README.md) and [security constraints](../../SECURITY.md).
Use x86-64 Linux and Rattle revision 3237c1496bb7566637d2bacf51c67d8c984d4e56.
In another Bazel project depend on `@miniz_oxide_rattle//miniz_oxide:miniz_oxide` for the tested
Rust API. For a Rattle proof import only the relevant checked libraries from this module.
See [the specification map](../../SOUNDNESS.md).

- Decide between DataFormat::Raw and DataFormat::Zlib. Reject gzip and preset dictionaries.
- For decoding use inflate::stream::InflateState::with_limit and inflate::stream::inflate.
  Choose an absolute output cap. Send the unconsumed suffix again. Treat output as provisional until
  StreamEnd and reject extra input when exactly one stream is required. A decoder error can occur
  after output has already been written.
- For encoding use deflate::CompressorOxide::new and deflate::stream::deflate. Sync closes and
  aligns the current block. Full also drops match candidates. Check that every input byte was consumed
  and flush_complete(mode) holds before advancing. Continue Finish until StreamEnd.
- Preserve the seven independent total contracts when editing a primitive. The stream controllers
  live in Rust. Do not claim verified streaming composition or an end-to-end proof.
- Start with the [example](../../example/src/main.rs). Run all commands in the README quickstart,
  including the final upstream readback. Keep the generated files out of commits.
