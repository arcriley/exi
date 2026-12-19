# Simplifying the EXI decoder

## Review at `f2c2a86`, with wasm in mind

This section reviews where decoding time goes now, natively and in
wasm, and which changes would buy the most speed for the least code.
Everything else in this file was written earlier.

### Summary

1. **Route `transcode` through `drain`.** Measured. Every caller of
   `transcode` becomes 25 to 33% faster, in wasm too. It takes 16 more
   lines. Applied after this review.
2. **Compressed decoding is slow because of the event queue, not
   DEFLATE.** Measured. A faster inflater saved 0 to 7%. In wasm,
   `Reader::next` itself takes 46% of the time. Every event of a block
   waits in the queue as a 136-byte record.
3. **libexi's DOM parser builds a whole tree in less time than its SAX
   path takes just to deliver events.** Copying the input is not the
   reason: removing the copy saved 0 to 3%. The time goes into name
   numbering, start tags and event delivery.
   See `AGENTS.Refactor.md`.
4. **Decoding with a fixed coding helps wasm more than native.**
   Measured. It saved 8 to 11% in wasm but only 2 to 4% natively, and
   the wasm binary grew by 62 KB. That is a trade-off for Arc to make.
5. **Don't write a wasm SIMD scanner.** Measured. Building with
   `simd128` changed nothing. Byte scanning is not the bottleneck. The
   time goes into the work done for each event.

### How this was measured

- Host: Ryzen 5 5500U, pinned to logical CPU 3 with `taskset`, governor
  `powersave`, rustc 1.102.0-nightly, release profile.
- Wasm: `wasm32-unknown-emscripten` (emcc 7.0.1), run under Node
  26.12.1 on the same pinned CPU. The repo's own benches run unchanged
  under Node, so the native and wasm numbers come from the same harness.
  Build them like this:

  ```sh
  source ~/work/emsdk/emsdk_env.sh
  export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="-C link-arg=-sALLOW_MEMORY_GROWTH=1 -C link-arg=-sNODERAWFS=1"
  CARGO_TARGET_DIR=target/wasm-bench cargo +nightly bench --no-run \
      --target wasm32-unknown-emscripten --bench throughput --features dom,xsd
  node target/wasm-bench/.../throughput-*.js decode orders
  ```

  Without `ALLOW_MEMORY_GROWTH` the bench stops with `unreachable`.
  With `NODERAWFS` the wasm run writes the real `target/bench/*.csv` and
  overwrites the native results.
- Profiles: `perf` is not allowed on this host (`perf_event_paranoid`
  is 2). Instead, wasm built with `-C link-arg=--profiling-funcs` and
  run with `node --cpu-prof` gives a sampling profile with Rust function
  names. Counting only the samples below `drain` leaves out setup.
- Comparisons ran in alternating order (A B B A) on the same CPU. The
  times are the bench's own medians. Results, logs, profiles and patches
  are in `target/claude-bench/` (ignored by Git).

### XML text: events and trees

Medians in milliseconds, 1 MiB inputs. "SAX" counts elements,
attributes and text bytes (`benches/sax.rs`). "DOM" builds and frees
a tree (`benches/xml.rs`, shared pool). expat and libxml2 are not built
for wasm.

| Input | libexi SAX | expat | libxml2 SAX | libexi DOM | libxml2 DOM | libexi SAX, wasm | libexi DOM, wasm |
|---|---:|---:|---:|---:|---:|---:|---:|
| Orders | 9.56 | 10.39 | 7.06 | 6.35 | 25.88 | 13.02 | 8.99 |
| SVG | 4.04 | 6.19 | 4.49 | 3.47 | 11.82 | 5.80 | 4.40 |

libexi's SAX path beats expat on both inputs. It beats libxml2 on SVG
and is 35% slower on orders. libexi's DOM is 3.4 to 4 times faster than
libxml2's.

The surprising part is that **libexi's DOM is faster than libexi's
SAX**, even though the DOM also builds a tree. They use two parsers.
The [DOM parser](src/dom/parse.rs) reads the input slice in place.
`XmlReader` used to copy its input into `self.text` first.
`XmlReader::from_slice` (`bf61edb`) now parses a whole UTF-8 document
where it lies, but that saved only 0 to 2% for SAX and 3% for the DOM.
The copy loop is cheap. In the wasm profile, `prepare` looked expensive
only because it inlines `produce`, which does the parsing.

Building the DOM from SAX events took 14.4 ms on orders, against 6.1 ms
for the direct parser (SVG: 5.5 against 2.9). With less inlining, the
wasm profile of that path splits as follows. Name numbering and
resolution take about 22%, start tags about 21%, and the event state
machine and delivery about 22%. The builder glue takes about 10%. Tree
allocation takes about 14%, which the direct parser pays as well.
Skipping name-string resolution alone saved at most 5% of SAX time
natively. No single change closes the gap. Arc chose to keep the direct
parser until SAX catches up (plan 2 in `AGENTS.Refactor.md`).

Three changes since then, timed natively in alternating order with the
harness `domsax` (scratchpad, not in the repo):

| Change | SAX orders | SAX SVG | DOM via SAX, orders | DOM via SAX, SVG |
|---|---:|---:|---:|---:|
| Before | 8.41 | 3.52 | 14.57 | 5.39 |
| `NameCache` key without `memcpy` | ±0 | −3% | ±0 | −1% |
| Events carry the `GlobalName` from the cache, so `xname` skips the session tables | −7% | −6% | −4% | −5% |
| The SAX DOM reserves nodes as the direct parser does | — | — | −9% | +2% |
| After | 7.82 | 3.32 | 12.5 | 5.2 |

The direct parser takes 6.3 and 2.95 ms, so the gap is now 2.0× on
orders and 1.75× on SVG. A native profile, from a `SIGPROF` sampler
symbolized with `llvm-symbolizer --inlining`, splits the rest as follows.
The DOM builder takes 22%, start tags 18% and event delivery 17%. Libc
takes 16%; leaf `memcpy` calls come mostly from `alloc_node` and
`alloc_attr_and_text`, which both paths share. Names now take 10%.

Tried after that and left out, because neither changed the time by more
than run-to-run noise (1–2%):

- Handing the DOM builder each start tag whole, instead of one event per
  attribute and declaration. The builder's per-event dispatch is cheap;
  delivery costs on the reader's side, in building names and events.
- Boxing `Error`. It is 56 bytes, so every `Result` returns through
  memory, but returning through registers saved nothing.

What separates the two parsers is their shape. Orders has 138,449
events (27,120 start tags). Without delivering events, the reader takes
6.1 ms, about 44 ns an event, and the direct parser about 3.4 ms. The
reader can stop at any byte and resume when more input arrives, so it
keeps its state in the reader and passes each token through `prepare`,
`produce` and a pending event. The direct parser reads a whole document
in one loop with its state in local variables. Small changes to the
reader will not close a gap of that kind.

So the direct parser became the reader for whole documents. Its loop
moved to `xml/whole.rs`, generic over a `Target`: the tree is one
target, events for `XmlReader::visit` the other. `visit` on a reader
from `from_slice` reads the document there; for anything it leaves to
the streaming reader (a DOCTYPE, non-ASCII names, an error), the
streaming reader reads the document again and skips the events already
delivered. A test requires the same events and positions from both
readers over the fixtures and the W3C test documents (561 of 588 are
read whole). XML events no longer carry session `NameId`s, and names
from whole documents carry no `GlobalName` either.

`cargo bench --bench sax`, new case `slice` (`visit` over `from_slice`),
in ms, against the commit before:

| Document | Before | After | Change | expat | libxml2 |
|---|---:|---:|---:|---:|---:|
| logo-1k | 0.015 | 0.007 | −53% | 0.015 | 0.010 |
| orders-64k | 0.495 | 0.335 | −32% | 0.642 | 0.440 |
| svg-64k | 0.227 | 0.190 | −16% | 0.395 | 0.295 |
| orders-1m | 7.81 | 5.28 | −32% | 10.38 | 7.08 |
| svg-1m | 3.34 | 2.85 | −14% | 5.97 | 4.44 |
| orders-16m | 127.3 | 86.4 | −32% | 170.6 | 112.9 |

Schema inference reads its documents this way too: `infer orders` went
from 26.4 to 22.1 ms and `infer svg` from 11.9 to 11.0 ms. The DOM is
unchanged. `transcode` from XML still uses `next`, so XML to EXI is
unchanged; overriding `XmlReader`'s `drain` with `visit` would speed it
up, but `visit` poisons the reader when the sink fails, and the default
`drain` does not.

Schema learning then moved into the tree (`dom::learn`, replacing the
`infer` feature). Testing a value only against the types still possible
took learning from events to 15.1 ms for orders and 6.8 ms for svg.
Learning from a parsed tree, borrowing its text, takes 10.8 and 4.1 ms
after `parse_xml` (6.2 and 2.9 ms); from XML text to the learned
schema is 17.1 and 7.1 ms. Grammars built straight from the learned
declarations take 0.14 and 0.23 ms; compiling the learned XSD took 0.20
and 0.41 ms. The old `parse_xml_learning`, a tree and grammars in one
pass over events, took 30.8 ms for orders. Measured with
`cargo bench --bench throughput --features dom,xsd -- learn` (and
`infer`), pinned to one CPU.

### EXI: libexi against EXIficient

The same EXI streams and options. Each timed run creates a reader and
counts events in memory (`throughput -- --exificient`). EXIficient
1.0.7 runs on Java 27 after warm-up. There is no EXIficient for wasm.
The wasm column is the `decode-all` case of `throughput`, which also
reads the options document.

| Stream | Events | libexi | EXIficient | libexi, wasm |
|---|---:|---:|---:|---:|
| Orders, schema-less, byte | 138,449 | 13.34 | 8.85 | 19.30 |
| Orders, schema-less, bit | 138,449 | 15.04 | 8.62 | 22.03 |
| Orders, strict, byte | 107,604 | 8.26 | 6.77 | 11.15 |
| Orders, strict, bit | 107,604 | 8.97 | 6.85 | 12.12 |
| SVG, schema-less, byte | 46,687 | 5.70 | 10.33 | 7.86 |
| SVG, schema-less, bit | 46,687 | 7.15 | 11.89 | 10.10 |
| SVG, strict, byte | 38,234 | 4.55 | 9.17 | 5.93 |
| SVG, strict, bit | 38,234 | 5.39 | 10.94 | 7.88 |

These agree with the earlier table below. libexi decodes SVG about
twice as fast as EXIficient. It is 1.2 to 1.75 times slower on orders,
which has many short repeated values. Per event, schema-less orders
costs libexi 96 ns natively and 139 ns in wasm. EXIficient needs 64 ns,
and parsing the XML text with libexi takes 69 ns per event. **Decoding
EXI is still slower than parsing the same document as XML text**, on
both targets. EXI's smaller input does not make up for the work it does
on each event.

### What wasm costs

| Path | Native | Wasm | Wasm / native |
|---|---:|---:|---:|
| XML SAX, orders | 9.56 | 13.02 | 1.36 |
| XML DOM, orders | 6.35 | 8.99 | 1.42 |
| EXI `decode-all`, orders, byte | 14.06 | 19.30 | 1.37 |
| EXI `decode-all`, orders, bit | 15.13 | 22.03 | 1.46 |
| EXI pull (`transcode`), orders, byte | 18.94 | 28.95 | 1.53 |

The pull path pays the most. Each `next()` returns a 200-byte
`Result<Step>`, and an `Event` alone is 160 bytes. Bit-packed decoding
pays more than byte-aligned, because wasm does not inline the
`BodyDecoder` dispatch as well.

In the wasm profile of `decode-all` on schema-less bit-packed orders,
`engine::decode` takes 23% of the samples. `BitDecoder::nbit` takes
10%, and `read_uint`, `read_hit`, `read_value`, `read_chars` and the
value table take about 22% together. `Session::event` and
`resolve_name_at` take 15%. Building names costs time on every event,
in the EXI reader and the XML reader alike.

### Experiments

Each one was measured against the commit before it, in alternating
order. The patches are in `target/claude-bench/`.

| # | Change | Native | Wasm | Cost |
|---|---|---|---|---|
| E1 | Build wasm with `-C target-feature=+simd128` | — | no change in SAX or EXI decoding | none |
| E2 | flate2 `zlib-rs` in place of `miniz_oxide` | SVG compressed −5 to −7%, orders unchanged | not run | one more dependency |
| E3 | `transcode` calls a new provided `EventSource::drain` | orders pull 18.3 → 13.5 ms (byte), 19.8 → 15.4 (bit), strict 12.4 → 8.4; decode-to-xml 33.2 → 28.0 | orders pull 29.0 → 19.2 ms | +16 lines |
| E4 | `drain` decodes with a concrete `BitDecoder` or `ByteDecoder` | −2 to −4% bit, −1 to −2% byte | −9 to −11% schema-less, −4 to −8% strict | +28 lines, +62 KB wasm (+3.8%) |

With E3 and E4 applied, `cargo test --all-features --no-fail-fast`
gave 1263 passed and 1 ignored. The two `tests/wasm.rs` cases failed
only because the experiment ran from a worktree under `target/`, and
their `[patch]` points at the main checkout.

**E3** adds one provided method to `EventSource`:
`fn drain(&mut self, sink: &mut dyn EventSink) -> Result<Status>`. Its
default loops over `next()`. `Reader` overrides it with its inherent
`drain`, and the `&mut S` and `Box<S>` impls forward it. `transcode`
then becomes `src.drain(&mut &mut *sink)`. The one virtual call per
event costs less than what it saves: E3 pull times match `decode_all`.
That speeds up everything built on `transcode`: EXI to XML, the Python
bindings and the CLI's XML path. `Document::read` uses each event's
`EventMeta`, so it still calls `next()`. A `drain` that also passes
metadata would cover it as well.

**E4** moves the `drain` loop into a generic function and calls it once
per refill, with the decoder type known. Natively, LLVM already
predicts the `BodyDecoder` match well. In wasm it does not, and the
gain is real. A browser build with one coding gets the same gain for
free, because then `BodyDecoder` has one variant. For example,
`bit-packed` off makes byte alignment the only coding. Decide E4
together with the choice of codings for the browser build.

### Compressed and pre-compressed streams

In a block, the structure comes before the values (EXI 9.3). So the
reader keeps every event in `queue` until the block's values have been
read. The default `blockSize` is 1,000,000 values, so for these inputs
the queue holds the whole document. Each entry is `(Out, EventMeta)`:
96 + 40 = 136 bytes, according to `-Zprint-type-sizes`. Then
[`step`](src/reader/delivery.rs#L220) pops each entry and moves it into
`self.out`, which drops the previous one.

The profile below `drain` for compressed orders in wasm:

| Function | Samples |
|---|---:|
| `Reader::next` (inlines `step`, `enqueue`, `retain_event`) | 45.8% |
| `engine::decode` | 8.5% |
| `memcpy` | 5.3% |
| inflate (`miniz_oxide` + `inflate_stream`) | 3.6% |

Inflating takes about 2 ms of the 42 ms. The rest is the queue.
Proposal, not yet measured: keep the queue as compact records, such as a
terminal, a `NameId`, a prefix and an index into a value array (about
16 bytes). Compute `EventMeta` when an event is released instead of
storing it. Keep `CM`, `PI`, `DT` and `ER` strings in a side buffer, as
`str_buf` already does for literals. This keeps the design and changes
only what it stores. Compressed decoding should then fall from about
three times bit-packed decoding toward the cost of inflating.

### Smaller items

- `Session::event` and `name()` resolve each event's names on every
  event. A name goes from the session number, to the global id, to the
  entry, to the chunk bytes. In wasm every one of those steps is a
  bounds check. A small cache keyed by `NameId` holding the resolved
  `Name` could help both readers. Not measured. Look at it after 2
  and 3.
- Schema-less orders spends about 6% interning repeated values into
  the global pool (`intern`, `find`, `xorshift32`, the `HashMap`).
  EXIficient keeps its value table within the stream. The global pool
  is a design decision, so this note only records what it costs.
- The `scan.rs` dead-code and `unused_mut` warnings are fixed.

### Order of work

1. E3: small, measured, and every `transcode` user gains. Done.
2. The compact block queue: the largest remaining multiple, contained
   in `reader.rs`, `reader/delivery.rs` and `reader/blocks.rs`.
3. Make SAX as fast as `dom/parse.rs`. Done: both now use
   `xml/whole.rs`.
4. E4, or a browser build with one coding, once the browser features
   are chosen.
5. Name resolution and value interning, after measuring again.

## Implementation results

The reader now delivers ordinary events from [decoded fields](src/reader/session.rs#L149).
Only events that must wait go through [queue storage](src/reader/delivery.rs#L107).
Pull and bulk delivery share [one grammar transition](src/reader/session.rs#L34).
Local value hits use [one partition lookup](src/coding/names.rs#L366).

Use `next()` for metadata or individual events, `decode_all` for a complete
slice and [`drain`](src/reader/bulk.rs#L97) to send buffered events to a sink.
The CLI now uses bulk delivery. The generic `transcode` loop still uses
`next()`. The bulk loop borrows the ring's two slices and returns to
`next()` for incomplete events, new names needing a probe, spilled input,
blocks, preserved prefixes, self-contained mode and frames. The reduction
in work per event came with a source size cost of 99 net lines across
the library and CLI, including the new API and its doctest.

### Measured time per document

Release builds before and after the change ran on the same host and
logical CPU in alternating order (before, after, after, before). Each
number is the mean of two seven-batch medians in milliseconds. Each
column compares the same API with the same counting sink.

| Input | Byte pull, before → after | Byte decode_all, before → after | Bit decode_all, before → after |
|---|---:|---:|---:|
| Orders | 24.04 → 22.71 | 25.33 → 18.33 | 28.47 → 20.32 |
| SVG | 9.19 → 8.69 | 9.89 → 7.14 | 11.10 → 8.36 |
| Repeated lines | 20.26 → 17.58 | 21.66 → 13.66 | 22.76 → 14.57 |
| Empty elements | 12.21 → 11.23 | 13.64 → 8.03 | 14.26 → 8.59 |

The production bulk reader took 1.70 ms longer on orders than the
restricted prototype. The measurements include streaming support with
4 KiB buffers. The local timing log is `target/decoder-change/timings`.

The repository benchmark also tested the effect of a strict schema
inferred ahead of time. Run
`cargo bench --bench throughput --features dom,xsd -- decode orders byte`.
In a separate run the pull and bulk times were 22.86 and 18.04 ms
schema-less, and 15.76 and 11.90 ms with the strict schema. Both changes
helped on this document. These are host results. The RISC-V build was
checked, but board timings are still open.

### Reusing the selected production

When the grammar allows only one choice, the decoder can take it without
reading any bits. For a typed attribute or text value in a flat strict
grammar, the selected production already tells us both the datatype and
the next state. The reader keeps that state until the value is accepted.
This saves two lookups and lets the reader retry an incomplete value
without advancing the grammar twice.

In the local counting benchmark, the combined changes to event codes,
inlining and typed values reduced `decode_all` time on orders as follows.
The baseline already reused stored event codes. Each time is the mean
of two five-batch medians, in alternating build order, on the same CPU.
This benchmark includes the options document and inspects event data.

| Schema | Alignment | Before (ms) | After (ms) | Time saved |
|---|---|---:|---:|---:|
| None | Byte | 16.33 | 13.96 | 14.5% |
| None | Bit | 18.28 | 16.66 | 8.9% |
| Strict | Byte | 11.61 | 8.40 | 27.6% |
| Strict | Bit | 11.84 | 8.99 | 24.1% |

### Bit reads and learned attributes

The bit reader now shares one word load with the ASCII scanner. A value
can span up to five bytes. At a buffer boundary the reader copies just
the bytes it needs. For built-in grammars, an attribute already learned
usually needs neither a datatype lookup nor a change of state. The
reader and writer handle those attributes before looking for a schema
production. The special QName rule for `xsi:type` still applies. In a
flat strict grammar the writer derives the single event code width
directly from the production count.

The throughput benchmark ran on orders in alternating build order
(before, after, after, before). Each time is the mean of two ten-batch
medians in milliseconds. `decode-all` includes the options document.
`encode` includes XML parsing. Run `cargo bench --bench throughput
--features dom,xsd -- orders` to measure both.

| Schema | Coding | decode-all before → after | encode before → after |
|---|---|---:|---:|
| None | Byte | 14.60 → 14.04 | 40.79 → 39.35 |
| None | Bit | 16.92 → 15.48 | 40.00 → 40.02 |
| None | Compression | 46.67 → 45.22 | 63.59 → 61.29 |
| Strict | Byte | 8.29 → 8.33 | 38.06 → 36.07 |
| Strict | Bit | 8.96 → 8.67 | 36.78 → 36.28 |
| Strict | Compression | 25.83 → 24.93 | 45.72 → 44.31 |

### String table collisions

The old global index allocated a vector when two strings shared a
16-bit key. Each key now stores one ID. Each entry uses four more bytes
to link to the next ID with that key. Lookup checks the full 32-bit hash
and length before comparing bytes. A hash match alone cannot establish
that the strings are equal.

The local allocation test decoded schema-less bit-packed input with
a fresh global string pool and a counting sink. Peak heap counts live
bytes requested from the allocator above the starting level, including
grammar attachment and reader creation. The input was already in memory.
Calls include allocations and reallocations.

| Input | Calls before → after | Peak KiB before → after |
|---|---:|---:|
| 25,000 identical lines | 96 → 96 | 69 → 68 |
| 25,000 lines with a different number per line | 6,063 → 183 | 2,931 → 2,291 |
| Orders | 1,946 → 279 | 2,855 → 2,215 |
| SVG | 845 → 549 | 1,424 → 1,263 |

Repeating the alternating throughput comparison on orders with just the
index change gave the following times in milliseconds. The bit-packed
schema-less decode gain was small relative to variation across runs.

| Schema | Coding | decode-all before → after | encode before → after |
|---|---|---:|---:|
| None | Byte | 15.12 → 13.22 | 39.29 → 37.70 |
| None | Bit | 15.73 → 15.23 | 40.40 → 37.59 |
| None | Compression | 45.33 → 44.22 | 61.45 → 60.51 |
| Strict | Byte | 8.40 → 8.19 | 36.37 → 36.50 |
| Strict | Bit | 8.64 → 8.56 | 36.70 → 35.63 |
| Strict | Compression | 25.24 → 23.68 | 44.67 → 44.37 |

### Comparing EXI decoders

With Java 11 or later, run `fixtures/fetch-exificient.sh` once, then
`cargo bench --bench throughput --features dom,xsd -- --exificient`.
The benchmark writes `target/bench/exificient.csv`. Each row compares
the same EXI bytes and options. The harness checks the ordered events,
expanded names and values before reporting times. Strict mode removes
indentation in these examples, so it delivers fewer events.

Each timed run creates a reader, reads the bare header and counts events
through the end of the document. Both libraries use in-memory input.
XML parsing, schema inference, encoding, trace comparison, file I/O and
warmup are outside the timer. The Java harness uses the EXIficient core
decoder and warms up for at least two seconds per case.

Median milliseconds per document over ten batches on one logical CPU
of a Ryzen 5 5500U, using EXIficient 1.0.7 on Java 27 and a Rust release
build. Each source document is about 1 MiB.

| Input | Schema | Events | Byte libexi | Byte EXIficient | Bit libexi | Bit EXIficient |
|---|---|---:|---:|---:|---:|---:|
| Orders | None | 138,449 | 13.51 | 8.95 | 15.09 | 8.30 |
| Orders | Strict | 107,604 | 8.26 | 6.36 | 8.71 | 6.71 |
| SVG | None | 46,687 | 5.60 | 9.99 | 6.88 | 11.57 |
| SVG | Strict | 38,234 | 4.46 | 9.05 | 5.28 | 10.70 |

The largest gap is schema-less bit-packed orders. Libexi takes 6.79 ms
longer than EXIficient. Switching to byte alignment saves libexi 1.58 ms,
so bit unpacking alone cannot explain the gap. On SVG, libexi leads in
all four cases. Orders has roughly three times as many events as SVG.

## Expectations versus reality at `563a471`

The rest of this document records the original investigation and design
from 15 December 2026. References to the old reader describe that revision.

| Expectation | What the measurements tell us |
|---|---|
| A quarter of the bytes should take less time to read. | Bit-packed EXI reduced the orders document from 1,048,861 to 256,506 bytes. Both readers still delivered 138,449 events. XML took 9.73 ms and EXI took 25.88 ms. |
| Unpacking bits must account for most of the difference. | Byte alignment brought EXI down to 24.37 ms. That saved 1.51 ms out of a 16.15 ms gap. |
| Repeated names and values should make EXI very cheap. | Even 50,000 identical empty elements took 12.88 ms in byte-aligned EXI and 6.89 ms in XML. There were no attribute or text values to decode. |
| Removing allocations should close the gap. | Disabling value caching cut allocation and reallocation calls on orders from 1,840 to 82. Decoding took 24.11 ms and the stream grew by 67%. This changes both the lookup work and the bytes read. |
| A known schema should help. | In a separate orders run, a strict schema inferred in advance reduced byte-aligned decoding from 24.52 to 16.94 ms. Inference was outside the timer. The schema also changed the wire representation. |

The most useful result was how consistently the experimental reader saved
time **per event** across very different documents.

| Input | Events | XML | Byte EXI | Experimental byte EXI | Saved per event |
|---|---:|---:|---:|---:|---:|
| Orders | 138,449 | 9.73 ms | 24.37 ms | 16.63 ms | 56 ns |
| SVG | 46,689 | 4.11 ms | 9.31 ms | 6.63 ms | 57 ns |
| 25,000 identical line items | 125,004 | 8.85 ms | 20.15 ms | 13.68 ms | 52 ns |
| 50,000 empty elements | 100,004 | 6.89 ms | 12.88 ms | 8.21 ms | 47 ns |

On orders the experiment recovered about half the gap with XML. Matching
XML would still require saving another 6.90 ms, or about 50 ns per event.
We have no measurement showing that the schema and reader savings add
together. A useful next comparison would run both readers with both
grammars on the same document once the new path supports typed values.

Both decoders in the experiment were written in Rust. On this host an
`Event` occupies 160 bytes and a `Step` occupies 200. These sizes tell us
how much space the types require. They cannot tell us how many bytes the
compiler actually copies. The experiment gives us a reason to simplify
the path through those types. It gives us no estimate of a language cost.

## Follow one line item

Consider the second occurrence of this element in the same stream.

```xml
<line sku="ABC" qty="16" price="34.75"/>
```

It produces five events. Once the built-in grammar has learned `AT(sku)`,
the event code identifies the attribute by number. The decoder already
avoids scanning or hashing the letters `sku` on that hit. It still has to
decode the value, update the grammar and give the application a name it
can use. The next line might omit `qty`, reorder the attributes or add
`discount`. The stream tells us which happened.

Here is what happened to that one attribute at baseline.

1. [`read_event`](src/reader/decode.rs#L177) finds the available input and
   constructs a body decoder at the current bit offset.
2. [`engine::decode`](src/engine/wire.rs#L140) looks up the production
   and fills `Decoded` with the event code, name, value and type information.
3. [`apply`](src/reader/session.rs#L34) updates the grammar and builds `Out::AT`,
   converting the decoded value to an `OutVal`.
4. [`step`](src/reader/delivery.rs#L220) already skips the queue when it can. It
   creates metadata, resolves the name and value and returns `Step::Event`.
5. [`transcode`](src/stream.rs#L391) passes the event to the sink and
   discards the metadata.

The queue stays empty for this example. Deleting it would break valid
streams and leave most of this work in place.

## What I would change

### 1. Keep the current event in one place

```text
Today       Decoded → Out::AT → Event::Attribute → caller
Proposed    Decoded ──────────→ Event::Attribute → caller
If delayed  Decoded → queued Out::AT → Event::Attribute when ready
```

Start with the existing `Decoded` scratch space. Have `apply` perform the
grammar transition once and leave the result there. For an end element,
save the name and prefix from the frame being popped. For `xsi:type` and
`xsi:nil`, finish the existing type and grammar checks before exposing
the event. Keep start-of-document delivery in the header reader.

For an immediately available event, resolve its name and value directly
from that scratch space and the session tables. A literal can use the
text we just decoded. A table hit can use the value ID. An owned typed
value can lend its public view until the next read.

Reserve `Out` for events that must survive another decode. Move the
conversion into the queue insertion code. This should remove the
`OutVal::DecText` case and the choice between temporary and buffered
text in `out_val`. Keep storage for a popped queued event while the
caller borrows it. Make `skip_element` check the delivered end event
and depth instead of inspecting `self.out`.

| When delivery has to wait | What must survive |
|---|---|
| A later namespace declaration supplies the element prefix. | Keep the start element and following events in order until the prefix is known. |
| A compressed or pre-compressed block carries values after its structure. | Keep the queue indices and fill the values before releasing the block, as [the block reader](src/reader/blocks.rs) does today. |
| A self-contained fragment changes the active string tables. | Preserve the outer names until delivered and suppress the repeated fragment boundaries. |
| A queued value could be evicted before delivery. | Copy it into stable storage while it is valid. |

I would judge this change first on the ordinary `next()` path. If it
requires duplicating the grammar match or type checks, simplify the
representation before proceeding.

### 2. Let a sink consume several events from one input buffer

Keep `next()` for callers that inspect metadata or stop after one event.
Use a private loop inside `decode_all` to test bulk delivery. Both paths
should call the same code to read, validate and apply one production.
Only the pull interface needs to package the result as a `Step`.

Borrow the ring's two readable slices for the duration of the loop.
[`BodyDecoder`](src/coding/body.rs#L145) already accepts both slices.
Keep the cursor local so the reader never stores a reference into its
own ring. A small input buffer should work as well as a whole document.

```text
Open a decoder over the available input, bounded by the current frame.
For each event
    Remember its starting byte and bit.
    Decode and validate one production.
    Apply the transition once and record the committed cursor.
    Deliver the event, or retain it if later input must complete it.
On leaving the loop, consume input through the last committed cursor.
```

An incomplete event must be retryable. Keep the existing `TryTables`
and probe logic so a partial name cannot be learned twice. A valid
production can consume zero bits, so input exhaustion alone cannot end
the loop. Preserve alignment at fragment and document boundaries. If a
sink fails, leave the reader at the same event boundary as today's
`next()` followed by `sink.event()`.

The [ESP32-C6 line benchmark](benches/esp32c6/src/main.rs#L224) already
uses `decode_all`. The [host throughput benchmark](benches/throughput.rs#L208)
and [CLI](src/bin/exi.rs#L549) originally used `transcode`, which calls `next()`.
Speeding up `decode_all` alone would leave those callers on the old loop.
Measure both interfaces on the same machine. If batching earns its place,
expose the same loop as `reader.drain(&mut sink)` for callers that feed
chunks. It would return `Status::NeedInput` or `Status::End` on success.
Keep generic `transcode` working for every event source. No XML or DOM
redesign is needed.

### 3. Measure the remaining lookups

For a local value hit, [`read_value`](src/coding/names.rs#L339) asks for
the partition size to determine the bit width, then for the value.
Originally [both operations](src/tables.rs#L871) looked up the same name.
Try holding the partition through both reads. Check eviction and missing
indices, and measure repeated values alongside mostly unique values.
I would try this small change before adding another cache. An earlier
experiment specializing single-part event codes gave no consistent gain.

## What the prototype actually measured

Each row includes the changes above it. Times are for byte-aligned orders.

| Reader | Time | Incremental saving |
|---|---:|---:|
| Current streaming reader and counting sink | 24.37 ms | — |
| Bypass general queue handling, metadata, position reporting and `Step` | 21.90 ms | 2.47 ms |
| Also use a single decoder over the complete input | 19.80 ms | 2.10 ms |
| Also go from decoded fields through the grammar transition directly to the sink | 16.63 ms | 3.17 ms |

These differences measure groups of changes. The second experiment also
avoids refills and partial-input handling. The final one handles a limited
set of events. **16.63 ms is a reference point for a prototype.** The
first production change should preserve streaming and errors, and its
benefit needs to be measured independently.

## How to decide what stays

1. Before changing the reader, capture events, metadata, error kinds and
   positions from the current implementation. Compare every split point of
   small fixtures, including a name split across two reads, a value larger
   than the ring, zero-bit events and truncated input.
2. Exercise typed values, prefixes, table eviction, limits, skip and resume,
   frames, consecutive streams, compressed blocks and sink failures. Check
   that a reader error still poisons the reader until reset. Start with
   [core](tests/core.rs), [codings](tests/codings.rs) and the
   [interoperability fixtures](tests/fixtures.rs).
3. Measure each change separately on the host and ESP32-C6. Compare pull
   and bulk delivery, byte and bit coding, schema-less and strict grammars.
   Record time per document, time per event, peak memory and firmware size.
   Keep the simpler implementation when times overlap.

### Measurement record

The host ran release builds on an AMD Ryzen 5 5500U pinned to logical
CPU 3. Times are medians of 11 batches for orders and 9 for the other
inputs, each at least 40 ms. The regular XML and EXI readers used 4 KiB
buffers and the same counting sink. Each iteration created a reader and
reused the grammar attachment and global string pool. The timer excluded
I/O, encoding and tree construction.

The prototype matched every owned event from `Reader::decode_all` on
these four schema-less documents in both byte and bit coding. That check
does not cover metadata, malformed input or general stream handling.
The prototype has only run on the host. Local records are the four
`*.clean` files in `target/exi-cost-tObw/` and the earlier strict-schema
comparison in `target/learn-exi-JvsK/results.tsv`. Both directories are
ignored by Git.
