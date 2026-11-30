package org.zigzag.experimental;

import java.io.BufferedInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;

/** Compare provider bytes before opening a potentially destructive output stream. */
final class DocumentSnapshot {
    interface Reader {
        InputStream open() throws IOException;
    }

    interface Writer {
        void write() throws IOException;
    }

    private DocumentSnapshot() {}

    static boolean matches(InputStream source, Path snapshot) throws IOException {
        if (source == null) throw new IOException("Provider returned no input stream");
        try (InputStream actual = new BufferedInputStream(source)) {
            if (!Files.exists(snapshot)) return actual.read() == -1;
            try (InputStream expected = new BufferedInputStream(Files.newInputStream(snapshot))) {
                byte[] a = new byte[65536];
                byte[] b = new byte[a.length];
                while (true) {
                    int n = fill(actual, a);
                    int m = fill(expected, b);
                    if (n != m) return false;
                    for (int i = 0; i < n; i++) {
                        if (a[i] != b[i]) return false;
                    }
                    if (n == 0) return true;
                }
            }
        }
    }

    private static int fill(InputStream in, byte[] buffer) throws IOException {
        int count = 0;
        while (count < buffer.length) {
            int n = in.read(buffer, count, buffer.length - count);
            if (n < 0) break;
            if (n == 0) {
                int next = in.read();
                if (next < 0) break;
                buffer[count++] = (byte) next;
            } else {
                count += n;
            }
        }
        return count;
    }

    /** Adopt an imported version without replacing a snapshot referenced by a tab. */
    static Path adopt(Path imported, Path target) throws IOException {
        if (Files.exists(target)) {
            if (matches(Files.newInputStream(imported), target)) return target;
            Path version = Files.createTempDirectory(target.getParent(), "version-");
            target = version.resolve(target.getFileName());
        }
        Files.move(imported, target);
        return target;
    }

    static void publish(Path previous, Path staged, Reader reader, Writer writer) throws IOException {
        if (!matches(reader.open(), previous)) {
            throw new IOException("Document changed outside ZigZag; use Save As to keep your edits");
        }
        writer.write();
        if (!matches(reader.open(), staged)) {
            throw new IOException("Provider did not retain the complete document; use Save As");
        }
    }
}
