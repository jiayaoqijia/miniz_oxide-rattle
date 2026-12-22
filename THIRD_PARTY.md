# Third-party material

[The reference crate](https://crates.io/crates/miniz_oxide/0.9.1) is miniz_oxide 0.9.1, licensed under
MIT, Zlib or Apache-2.0. See [the MIT notice](licenses/miniz_oxide-MIT.md). Its API informed the
streaming interface. The comparison binary fetches it and adler2 2.0.1 through Cargo. Their exact
source checksums are in [the lock](tests/oracle/Cargo.lock). Neither crate is linked into the port.

The wire formats are [RFC 1950](https://www.rfc-editor.org/rfc/rfc1950.txt) and
[RFC 1951](https://www.rfc-editor.org/rfc/rfc1951.txt). The power bound for the bit register adapts
the GPL-3.0-only scale proof of [weezl-rattle](https://github.com/jiayaoqijia/weezl-rattle/tree/27ef6d3fde43fc1481841620fa43e00e3c0ed7b5/lzw_bits)
by jiayaoqijia. Other code and tests here are distributed under [GPL-3.0-only](LICENSE).

The external [Rattle toolchain](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56)
and its standard library are used via a local checkout. MODULE.bazel locates that checkout. The caller pins it.
