# Contributing

Start with the relevant RFC field or state transition. Update the model and its implementation together.
Preserve existing contracts and make the preconditions of calling across the Rust boundary explicit. Include
a synthetic case with split input, a one-byte output buffer and a negative or boundary case. Exercise
both directions against the pinned independent reference.

Run the entire [quickstart](README.md#quickstart) on x86-64 Linux. Record the full Bazel build exit
status and both replay summaries. A .dev target cannot establish a proof. Demonstrate a failed value
obligation by changing a result locally. Restore the source and rerun before submitting. Do not add
unproved declarations or bypass proof checks.

Use the project's GPL-3.0-only license, a GitHub noreply commit identity and no generated binaries,
private data or credentials. Report suspected vulnerabilities privately as described in SECURITY.md.
