# Simplifying the EXI decoder

## Implementation results

The reader now delivers ordinary events from [decoded fields](src/reader.rs#L635).
Only events that must wait go through [queue storage](src/reader.rs#L1808).
Pull and bulk delivery share [one grammar transition](src/reader.rs#L544).
Local value hits use [one partition lookup](src/coding/names.rs#L366).

Use `next()` for metadata or individual events, `decode_all` for a complete
slice and [`drain`](src/reader.rs#L1184) to send buffered events to a sink.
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
`cargo bench --bench throughput --features infer -- decode orders byte`.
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
--features infer -- orders` to measure both.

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
`cargo bench --bench throughput --features infer -- --exificient`.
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

1. [`read_event`](src/reader.rs) finds the available input and
   constructs a body decoder at the current bit offset.
2. [`engine::decode`](src/engine/wire.rs#L252) looks up the production
   and fills `Decoded` with the event code, name, value and type information.
3. [`apply`](src/reader.rs) updates the grammar and builds `Out::AT`,
   converting the decoded value to an `OutVal`.
4. [`step`](src/reader.rs) already skips the queue when it can. It
   creates metadata, resolves the name and value and returns `Step::Event`.
5. [`transcode`](src/stream.rs#L349) passes the event to the sink and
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
