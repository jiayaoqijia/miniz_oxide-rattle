---
name: Stream or build report
about: Show a reproducible discrepancy on synthetic data.
title: ""
labels: ""
assignees: ""
---

Follow SECURITY.md for suspected vulnerabilities.

## Reproduction

Include the commit, compiler revision, target, format, synthetic input and caller buffer sizes. Give
the input slices, flush values, reported counts and status for each call.

## Expected and observed results

Include the reference version and explain whether the disagreement concerns decoded bytes, output
limits or control flow. Different compressor output alone can be valid. Omit secrets and private paths.
