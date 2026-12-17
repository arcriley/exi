<p align="center"><img src="https://raw.githubusercontent.com/arcriley/exi/main/exi-logo.svg" alt="exi" width="480"></p>

# exi

exi is an implementation of the W3C [Efficient XML Interchange (EXI) 1.0](https://www.w3.org/TR/exi/)
format in Rust, with a C ABI. EXI is a compact binary form of XML: any XML document can
be sent as EXI and turned back into XML with the same elements, attributes and text.
[What a round trip keeps](#what-a-round-trip-keeps) depends on the options chosen.

## What it does

- Reads and writes EXI 1.0 streams: bit-packed, byte-aligned, pre-compression and
  compression (DEFLATE), with or without schemas, strict or not.
- Canonical EXI, fragments, self-contained elements, and string tables shared across
  sessions.
- Compiles XML Schema (XSD) into EXI grammars, and learns schemas from example
  documents.
- Saves compiled grammars as `.exig` files, so a device can load grammars without an XSD
  compiler.
- Turns HTML pages into EXI and back, including an XHTML5 profile.
- Gives a document tree modeled on libxml2's, also in C.
- Has an `exi` command-line tool.

The engine is `no_std` with `alloc`, so it builds for small devices. XHTML5 with inline
SVG and XMPP streams are its main uses.

Interoperability with [EXIficient](https://github.com/EXIficient/exificient) is tested
against reference files EXIficient wrote. Where EXIficient differs from EXI 1.0, exi
follows EXIficient and documents the difference in the code.

## What a round trip keeps

Elements, attributes and text survive. EXI's fidelity options decide the rest;
`exi encode -p` names them.

| Part of the document | Without the option | Option |
|---|---|---|
| Comments | dropped | `Preserve.comments` (`-p comments`) |
| Processing instructions | dropped | `Preserve.pis` (`-p pis`) |
| DOCTYPE | dropped | `Preserve.dtd` (`-p dtd`) |
| Namespace prefixes | names keep their namespace; the decoder picks prefixes | `Preserve.prefixes` (`-p prefixes`) |
| Typed values, with a schema | the value in its standard form: `007` reads back as `7`, `3.50` as `3.5`, `1` as `true` | `Preserve.lexicalValues` (`-p lexical`) |

Never kept: the XML declaration, CDATA sections, character and entity references (their
text is kept), and whitespace inside tags.

With a schema, attributes come back sorted by name. A strict stream also drops
whitespace-only text between elements, and refuses content the schema does not declare
(`--non-strict` encodes it).

Some EXI options are not supported yet; [CHANGELOG.md](CHANGELOG.md) lists them.

## The `exi` tool

```sh
cargo build --release --features dom,xsd,xhtml5,html5ever
target/release/exi encode logo.svg -o logo.exi
target/release/exi decode logo.exi
target/release/exi compile schema.xsd -o schema.exig
target/release/exi encode -s schema.exig data.xml -o data.exi
target/release/exi learn data.xml -d xsd -o learned.exig
target/release/exi encode --html --xhtml5 page.html -o page.exi
```

`exi help` lists every command. A command that needs a feature the build lacks says
which one. `exi learn` (feature `dom`) writes the learned XSD documents and their
`.exig`; it replaced `exi infer`, and `exi::dom::learn::Learner` replaced the `infer`
feature. Learning reads document trees, so there is no longer a streaming learner.

## Python

From this checkout, run `python -m pip install .` in a virtual environment with
CPython 3.11 or later, Python development headers, a C compiler and Cargo.
The build enables the optional `python` feature. The extension exposes SAX
callbacks for XML and a DOM that reads and writes XML and EXI.

```python
from exi import dom, sax

document = dom.parseString("<message to='alice'><body>Hello</body></message>")
packet = document.toexi()
assert dom.parseString(packet).documentElement.getAttribute("to") == "alice"

parser = sax.IncrementalParser()
parser.setContentHandler(sax.ContentHandler())
parser.feed(b"<message/>")
parser.close()
```

## As a library

```rust
use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader, XmlWriter, XmlWriterConfig};
use exi::{Coding, Options, Reader, ReaderConfig, Writer, WriterConfig, transcode};

let strings = GlobalStrings::new(GlobalConfig::new())?;
let set = GrammarSet::schemaless();
let grammars = set.attach(&strings)?;
let xml = r#"<p xmlns="http://www.w3.org/1999/xhtml">a <b>b</b></p>"#;

// XML text to EXI.
let mut text: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
text.feed(xml.as_bytes());
text.end_input();
let opts = Options::builder().coding(Coding::ByteAligned).build()?;
let mut exi = Writer::new(Vec::new(), WriterConfig::new(opts, &grammars))?;
transcode(&mut text, &mut exi)?;
let bytes = exi.into_sink();

// And back.
let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
r.feed(&bytes);
r.end_input();
let mut out = XmlWriter::new(Vec::new(), XmlWriterConfig::new());
transcode(&mut r, &mut out)?;
assert_eq!(String::from_utf8(out.into_sink()).unwrap(), xml);
```

Readers and writers work on events, like expat or SAX, and take input in pieces of any
size. `cargo doc --all-features --no-deps --open` gives the full documentation; every
public item has an example.

## Features

The defaults are `std`, `xml`, `bit-packed`, `compression` and `exig`.

| Feature | Adds |
|---|---|
| `std` | I/O adapters and conveniences |
| `xml` | XML text reader and writer |
| `bit-packed` | bit-packed bodies |
| `compression` | pre-compression and DEFLATE compression |
| `exig` | load and save grammar files, and generate Rust from them at build time |
| `xsd` | the XML Schema compiler |
| `dom` | the document tree, and schemas learned from example documents |
| `html`, `html5ever`, `xhtml5` | HTML in and out, HTML parsing, the XHTML5 profile |
| `capi` | the C ABI (`libexi.so`) |

## Fixed grammar in firmware

Use the host build script in [EXIG.md](EXIG.md#build-a-fixed-grammar-into-firmware)
to turn one `.exig` file into Rust. The firmware can use the generated grammar
with default features disabled, so it can omit the XML and `.exig` loaders.

## C

Build the shared library with the `capi` feature.

```sh
cargo rustc --release --lib --features capi -- --crate-type cdylib
```

On Linux this produces `target/release/libexi.so`. `include/exi.h` declares the
reader, writer and grammar API. `include/exi_dom.h` declares the document tree,
and `include/exi_libxml_compat.h` maps libxml2's tree API onto it. The C ABI is
at version 0.13 and is not frozen.

## Building and testing

```sh
cargo test                                # default features
cargo test --all-features                 # everything
cargo build --lib --no-default-features   # the no_std engine
```

The [browser suite](tests/wasm/README.md) runs the
[ESP32-C6 reading codec](benches/esp32c6/README.md) in WebAssembly through Playwright.
Run it separately from `cargo test`.

The C tests need a C compiler, and use valgrind and libxml2 when they are installed.
To make the EXIficient reference files again (Java 11 or later):

```sh
fixtures/fetch-exificient.sh
java -cp 'fixtures/jars/*' fixtures/MakeFixtures.java fixtures/manifest.tsv
```

The W3C EXI test suite's interoperability cases run when they have been fetched (git
and unzip):

```sh
fixtures/fetch-w3c.sh
cargo test --all-features --test w3c -- --nocapture
```

## Benchmarks

```sh
cargo bench --features dom,xsd
cargo bench --bench codecs --features dom,xhtml5,html5ever
benches/compare.sh            # against xmllint, gzip, xz, zstd and EXIficient
```

`compare.sh` uses hyperfine for times when it is installed. The XMPP sessions the
`codecs` bench reads are made by `python3 benches/xmpp/gen_sessions.py`.

## Status

Under heavy development. The API is not frozen, there is some deep work to optimize decoding, so API changes are likely minor.

The largest piece is runtime grammar learning (`dom::learn`, part of the `dom` feature) which will allow greatly accelerated XML
parsing. Currently we are within 5% of the speed of libxml2 for parsing unknown schemas to DOM and slower for SAX.

## License

exi is available under either the [Apache License 2.0](LICENSE-APACHE) or the
[MIT license](LICENSE-MIT), at your choice.
