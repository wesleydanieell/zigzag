package org.zigzag.experimental;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;

/** Standalone host tests for the actual Android snapshot guard. */
public final class DocumentSnapshotTest {
    private static void check(boolean condition) {
        if (!condition) throw new AssertionError();
    }

    private static InputStream stream(byte[] bytes) {
        return new ByteArrayInputStream(bytes);
    }

    public static void main(String[] args) throws IOException {
        Path dir = Files.createTempDirectory("zigzag-snapshot-test");
        Path previous = dir.resolve("previous");
        Path staged = dir.resolve("staged");
        byte[] old = new byte[131079];
        Arrays.fill(old, (byte) 17);
        byte[] update = old.clone();
        update[update.length - 1] = 42;
        try {
            Files.write(previous, old);
            Files.write(staged, update);
            check(DocumentSnapshot.matches(stream(old), previous));
            check(!DocumentSnapshot.matches(stream(update), previous));
            check(!DocumentSnapshot.matches(stream(Arrays.copyOf(old, old.length - 1)), previous));
            check(!DocumentSnapshot.matches(stream(Arrays.copyOf(old, old.length + 1)), previous));
            byte[][] provider = {old};
            int[] writes = {0};
            DocumentSnapshot.Writer write = () -> { writes[0]++; provider[0] = update; };
            DocumentSnapshot.publish(previous, staged, () -> stream(provider[0]), write);
            check(writes[0] == 1);
            try {
                DocumentSnapshot.publish(previous, staged, () -> stream(provider[0]), write);
                throw new AssertionError("external edit overwritten");
            } catch (IOException expected) {
                check(expected.getMessage().contains("changed outside"));
                check(writes[0] == 1);
            }
            try {
                DocumentSnapshot.publish(previous, staged, () -> { throw new IOException("revoked"); }, write);
                throw new AssertionError("revoked read allowed write");
            } catch (IOException expected) {
                check(writes[0] == 1);
            }
            provider[0] = old;
            try {
                DocumentSnapshot.publish(previous, staged, () -> stream(provider[0]), () -> {});
                throw new AssertionError("silent provider failure accepted");
            } catch (IOException expected) {
                check(expected.getMessage().contains("did not retain"));
            }
            Path imported = dir.resolve("imported");
            Files.write(imported, old);
            check(DocumentSnapshot.adopt(imported, previous).equals(previous));
            check(Arrays.equals(Files.readAllBytes(previous), old));
            Files.write(imported, update);
            Path version = DocumentSnapshot.adopt(imported, previous);
            try {
                check(!version.equals(previous));
                check(version.getFileName().equals(previous.getFileName()));
                check(Arrays.equals(Files.readAllBytes(previous), old));
                check(Arrays.equals(Files.readAllBytes(version), update));
            } finally {
                Files.deleteIfExists(version);
                if (!version.equals(previous)) Files.deleteIfExists(version.getParent());
                Files.deleteIfExists(imported);
            }
            Files.delete(previous);
            check(DocumentSnapshot.matches(stream(new byte[0]), previous));
            check(!DocumentSnapshot.matches(stream(old), previous));
            System.out.println("DocumentSnapshot: all checks passed");
        } finally {
            try (java.util.stream.Stream<Path> paths = Files.walk(dir)) {
                for (Path path : paths.sorted(java.util.Comparator.reverseOrder()).toArray(Path[]::new)) {
                    Files.deleteIfExists(path);
                }
            }
        }
    }
}
