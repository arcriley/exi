# Fuzzing libexi

Fuzz targets for `cargo fuzz` (libFuzzer, nightly Rust). The goal before
1.0 is 24 hours on every target without a failure.

```sh
cargo install cargo-fuzz                # once
fuzz/seed.sh                            # from the repository root
cd fuzz
cargo +nightly fuzz run -O exi -- -max_total_time=3600 -rss_limit_mb=2048 -timeout=10
```

`seed.sh` fills `corpus/<target>` from `fixtures/` and, when it is there,
`fixtures/w3c`. The corpus and `artifacts/` are not in git. To replay a
failure, give its file instead of the options:
`cargo +nightly fuzz run -O exi artifacts/exi/crash-…`.

Every target must fail cleanly on bad input: an error, never a panic, a
hang or memory growth past the limit. Each also checks that two ways of
doing the same thing agree:

| Target | Input | Checks |
|---|---|---|
| `xml` | flags byte, XML text | `visit` and `next` give the same events, error and final position; input in pieces of 1 to 64 bytes gives the same events |
| `exi` | flags byte, EXI stream | schema-less or `fixtures/input/complex.exig` strict; `next`, `transcode` (the reader's `drain`) and `decode_all` agree, fed in pieces of 1 to 32 bytes, and in at most about 64 pieces (slow peers are the application's to drop) |
| `exig` | `.exig` file | what loads saves and loads again to the same digest and bytes |
| `xsd` | XSD document | what compiles survives the `.exig` round trip |
| `roundtrip` | flags byte, XML text | tree to schema-less EXI in each coding and back keeps elements, attributes and text |
| `learn` | flags byte, XML text | a learned schema compiles to the same digest as its grammars, and encodes its example strictly with the same content |
| `cdom` | XML text, NUL, calls | the C DOM used as a C program uses it: calls chosen by the input make, move, copy, change and free nodes, attributes and namespaces in two documents, each within its contract; the XML text written at the end reads back to the same tree. `CDOM_TRACE=1` prints the calls when replaying |

The first byte of the targets with flags chooses the options: the
XML reader's reporting, the schema, the size of the pieces, the coding,
or `Fit`.

`learn` skips documents that contain comments, PIs, a DTD or `xsi:`
attributes other than `xsi:nil="true"`. Strict streams cannot carry the
first three. The learner does not learn `xsi:type`, so a cast to a type
outside the learned one is refused. With lexical values the writer
keeps `xsi:nil="false"`, which needs a nillable element. It also skips
inputs over 16 KB: a learned sequence of k optional elements has an EXI
grammar of about k²/2 productions.

The C DOM is fuzzed through the Rust tree it wraps; the C tests run
under valgrind (`tests/c_dom.rs`).
