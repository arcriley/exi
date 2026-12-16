// In-memory EXI comparison. Both readers get the same bare stream and
// options.
use super::*;
use std::{fs, process::Command};

// Compare the ordered names and values outside the timed loop.
#[derive(Default)]
struct Trace(String);

impl EventSink for Trace {
    fn event(&mut self, e: &Event<'_>) -> exi::Result<()> {
        let (kind, name, value) = match e {
            Event::StartDocument => ("SD", None, None),
            Event::EndDocument => ("ED", None, None),
            Event::StartElement(n) => ("SE", Some(n), None),
            Event::EndElement(n) => ("EE", Some(n), None),
            Event::Attribute(n, v) => ("AT", Some(n), Some(v)),
            Event::Characters(v) => ("CH", None, Some(v)),
            _ => unreachable!("default fidelity"),
        };
        self.0.push_str(kind);
        if let Some(n) = name {
            write!(self.0, "{{{}}}{}", n.uri(), n.local_name()).unwrap();
        }
        if let Some(v) = value {
            self.0.push('=');
            self.0.push_str(v.write_lexical(&mut [0; 8192])?);
        }
        self.0.push('\n');
        Ok(())
    }
}

pub(super) fn run(strings: &GlobalStrings) {
    let mut results = Vec::new();
    let dir = common::out_dir().join("exificient");
    fs::create_dir_all(&dir).unwrap();
    let mut java = Command::new("java");
    java.current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "-Xms512m",
            "-Xmx512m",
            "-cp",
            "fixtures/jars/*",
            "benches/exificient/Decode.java",
        ])
        .arg(&dir);
    for (doc, xml) in [("orders", orders(1 << 20)), ("svg", svg(1 << 20))] {
        let schema = learn(xml.as_bytes());
        let folder = dir.join(doc);
        fs::create_dir_all(&folder).unwrap();
        for xsd in schema.schemas() {
            fs::write(folder.join(xsd.location), xsd.text).unwrap();
        }
        for (mode, set) in [
            ("plain", GrammarSet::schemaless()),
            ("strict", schema.grammars().unwrap()),
        ] {
            let g = set.attach(strings).unwrap();
            for (label, coding) in
                codings().into_iter().filter(|(c, _)| *c != "compression")
            {
                let case = format!("{doc}-{mode}-{label}");
                let options = opts(coding, mode == "strict");
                let cfg = WriterConfig::new(options.clone(), &g)
                    .header(exi::Header::Bare { cookie: false });
                let mut writer = Writer::new(Vec::new(), cfg).unwrap();
                parse(&g, xml.as_bytes(), &mut writer);
                let wire = writer.into_sink();
                let reader = || -> Reader<'_> {
                    Reader::new(ReaderConfig::new(&g).options(options.clone()))
                        .unwrap()
                };
                let mut trace = Trace::default();
                reader().decode_all(&wire, &mut trace).unwrap();
                fs::write(dir.join(format!("{case}.events")), trace.0)
                    .unwrap();
                fs::write(dir.join(format!("{case}.exi")), &wire).unwrap();
                java.arg(&case);
                let (_, stats) = measure(|| {
                    let mut count = Null(0);
                    reader().decode_all(&wire, &mut count).unwrap();
                    black_box(count.0);
                });
                results.push((case, wire.len(), stats));
            }
        }
    }
    println!("Checking event traces and warming up EXIficient...");
    let output = java
        .stderr(std::process::Stdio::inherit())
        .output()
        .expect("install Java 11+");
    assert!(
        output.status.success(),
        "EXIficient failed (run fixtures/fetch-exificient.sh for the jars)"
    );
    let rows = String::from_utf8(output.stdout).unwrap();
    assert_eq!(results.len(), rows.lines().count());
    let mut csv = String::from(
        "case,exi_bytes,events,libexi_ns,libexi_min_ns,libexi_max_ns,exificient_ns,exificient_min_ns,exificient_max_ns\n",
    );
    println!(
        "{:24} {:>12} {:>12} {:>12}",
        "Same EXI stream", "events", "libexi", "EXIficient"
    );
    for ((case, bytes, stats), row) in results.into_iter().zip(rows.lines()) {
        let fields: Vec<_> = row.split(',').collect();
        assert_eq!(fields[0], case);
        let median = Duration::from_nanos(fields[2].parse().unwrap());
        println!(
            "{case:24} {:>12} {:>12} {:>12}",
            fields[1],
            fmt(stats.median),
            fmt(median)
        );
        writeln!(
            csv,
            "{case},{bytes},{},{},{},{},{},{},{}",
            fields[1],
            stats.median.as_nanos(),
            stats.min.as_nanos(),
            stats.max.as_nanos(),
            fields[2],
            fields[3],
            fields[4]
        )
        .unwrap();
    }
    fs::write(common::out_dir().join("exificient.csv"), csv).unwrap();
    common::write_meta("exificient");
}
