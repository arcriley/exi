# Changelog

Each release lists what changed for users of the Rust crate, the C ABI
and the Python bindings. Versions follow [Semantic Versioning]; before
1.0, a minor version may break the API or the ABI.

[Semantic Versioning]: https://semver.org/

## Unreleased (0.9.0, first public beta)

The first public release. The Rust API, the C ABI (0.13) and the
`.exig` format may still change before 1.0.

### What it does

- Reads and writes EXI 1.0 streams: bit-packed, byte-aligned,
  pre-compression and compression, schema-less or schema-informed,
  strict or not.
- Canonical EXI, fragments, self-contained elements, and string tables
  shared across sessions.
- Compiles XML Schema into EXI grammars (feature `xsd`) and saves them
  as `.exig` files (feature `exig`).
- Learns a schema from example documents (`dom::learn`, `exi learn`).
  This replaces the `infer` feature and its streaming learner.
- An XML 1.0 reader and writer, HTML input and an XHTML5 profile.
- A document tree modeled on libxml2's, in Rust, C and Python.
- The `exi` command-line tool.
- Python bindings for `exi.sax` and `exi.dom`.

### Interoperability

Tested against EXIficient 1.0.7 reference files and the W3C EXI test
suite's interoperability cases: 2,930 of 3,172 encodings pass. The
known failures are listed with their reasons in `tests/w3c-known.tsv`.

### Not supported yet

These return `ErrorKind::Unsupported`:

- `schemaId ""` (XML Schema's built-in types only);
- element fragment grammars;
- `selfContained` in schema-informed streams that are not strict;
- datatype representation maps and user meta-data in the options
  document.

Also known:

- The `whiteSpace` facet of schema types is not applied.
- A strict stream with `Preserve.lexicalValues` writes `xsi:type` as a
  QName; EXIficient writes a string, so they cannot read each other's
  streams there.
