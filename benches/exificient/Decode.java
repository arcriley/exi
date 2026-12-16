// EXIficient 1.0.7 core reader, launched by the throughput benchmark.
import com.siemens.ct.exi.core.CodingMode;
import com.siemens.ct.exi.core.EXIBodyDecoder;
import com.siemens.ct.exi.core.EXIFactory;
import com.siemens.ct.exi.core.FidelityOptions;
import com.siemens.ct.exi.core.context.QNameContext;
import com.siemens.ct.exi.core.helpers.DefaultEXIFactory;
import com.siemens.ct.exi.grammars.GrammarFactory;
import java.io.ByteArrayInputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.Locale;

class Decode {
    final EXIFactory factory = DefaultEXIFactory.newInstance();
    final byte[] data;

    Decode(Path dir, String name) throws Exception {
        data = Files.readAllBytes(dir.resolve(name + ".exi"));
        if (name.endsWith("-byte")) factory.setCodingMode(CodingMode.BYTE_PACKED);
        if (name.contains("-strict-")) {
            Path schema = dir.resolve(name.split("-")[0]).resolve("schema.xsd");
            factory.setGrammars(GrammarFactory.newInstance().createGrammars(schema.toString()));
            factory.setFidelityOptions(FidelityOptions.createStrict());
        }
    }

    int read(StringBuilder trace) throws Exception {
        EXIBodyDecoder d = factory.createEXIStreamDecoder().decodeHeader(new ByteArrayInputStream(data));
        for (int count = 1; ; count++) {
            String kind;
            QNameContext name = null;
            Object value = null;
            switch (d.next()) {
                case START_DOCUMENT:
                    d.decodeStartDocument();
                    kind = "SD";
                    break;
                case END_DOCUMENT:
                    d.decodeEndDocument();
                    if (trace != null) trace.append("ED\n");
                    return count;
                case START_ELEMENT: case START_ELEMENT_NS:
                case START_ELEMENT_GENERIC: case START_ELEMENT_GENERIC_UNDECLARED:
                    name = d.decodeStartElement();
                    kind = "SE";
                    break;
                case END_ELEMENT: case END_ELEMENT_UNDECLARED:
                    name = d.decodeEndElement();
                    kind = "EE";
                    break;
                case ATTRIBUTE: case ATTRIBUTE_NS: case ATTRIBUTE_GENERIC:
                case ATTRIBUTE_GENERIC_UNDECLARED:
                    name = d.decodeAttribute();
                    value = d.getAttributeValue();
                    kind = "AT";
                    break;
                case CHARACTERS: case CHARACTERS_GENERIC: case CHARACTERS_GENERIC_UNDECLARED:
                    value = d.decodeCharacters();
                    kind = "CH";
                    break;
                default: throw new AssertionError("Unexpected event in benchmark input");
            }
            if (trace != null) {
                trace.append(kind);
                if (name != null) trace.append('{').append(name.getNamespaceUri()).append('}').append(name.getLocalName());
                if (value != null) trace.append('=').append(value);
                trace.append('\n');
            }
        }
    }

    long sample(int runs, int expected) throws Exception {
        long start = System.nanoTime();
        for (int i = 0; i < runs; i++) {
            if (read(null) != expected) throw new AssertionError("Event count changed");
        }
        return (System.nanoTime() - start) / runs;
    }

    public static void main(String[] args) throws Exception {
        Path dir = Path.of(args[0]);
        System.err.println("EXIficient 1.0.7 on Java " + Runtime.version());
        for (int i = 1; i < args.length; i++) {
            String name = args[i];
            Decode decoder = new Decode(dir, name);
            StringBuilder trace = new StringBuilder();
            int count = decoder.read(trace);
            String expected = Files.readString(dir.resolve(name + ".events"));
            if (!expected.contentEquals(trace)) {
                int p = 0;
                while (p < Math.min(expected.length(), trace.length()) && expected.charAt(p) == trace.charAt(p)) p++;
                throw new AssertionError(name + " mismatch at " + p + ": " +
                    expected.substring(p, Math.min(p+50, expected.length())) + " vs " +
                    trace.substring(p, Math.min(p+50, trace.length())));
            }
            long start = System.nanoTime();
            do { decoder.sample(1, count); } while (System.nanoTime() - start < 2_000_000_000L);
            int runs = (int)Math.max(1, 100_000_000 / decoder.sample(5, count));
            long[] ns = new long[10];
            for (int j = 0; j < ns.length; j++) ns[j] = decoder.sample(runs, count);
            Arrays.sort(ns);
            System.out.printf(Locale.ROOT, "%s,%d,%d,%d,%d%n", name, count, ns[5], ns[0], ns[9]);
        }
    }
}
