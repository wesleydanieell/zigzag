package org.zigzag.experimental;

import android.app.Activity;
import android.content.Intent;
import android.content.SharedPreferences;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import android.provider.DocumentsContract;
import java.util.HashSet;
import java.util.Set;
import org.json.JSONObject;

import java.io.File;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.Locale;
import java.util.Arrays;
import java.util.concurrent.atomic.AtomicReference;

/** Storage Access Framework. URIs and grants stay on Android's side. */
final class FileBridge {
    private static final int PICK = 4017;
    private static final long MAX_IMPORT = 256L * 1024 * 1024;
    private final Activity activity;
    private final SharedPreferences grants;
    private final AtomicReference<String> answer = new AtomicReference<>();
    private boolean saving;
    private boolean folder;
    private String proposed;
    private String[] allowed;

    FileBridge(Activity activity) {
        this.activity = activity;
        this.grants = activity.getSharedPreferences("document-uris", Activity.MODE_PRIVATE);
    }

    void begin(boolean save, boolean directory, String name, String extensions) {
        answer.set(null);
        activity.runOnUiThread(() -> {
            saving = save;
            folder = directory;
            proposed = name;
            allowed = extensions.toLowerCase(Locale.ROOT).split(",");
            try {
                Intent intent = new Intent(directory ? Intent.ACTION_OPEN_DOCUMENT_TREE :
                    (save ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT));
                if (!directory) {
                    intent.addCategory(Intent.CATEGORY_OPENABLE);
                    // Machine formats have inconsistent MIME registration; use
                    // the provider's picker and validate the extension on return.
                    boolean rasterOnly = !save && allowed.length > 0;
                    for (String ext : allowed) {
                        rasterOnly &= java.util.Arrays.asList("png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff").contains(ext);
                    }
                    intent.setType(rasterOnly ? "image/*" : (save && name.endsWith(".svg") ? "image/svg+xml" : "*/*"));
                    if (save) {
                        intent.putExtra(Intent.EXTRA_TITLE, name);
                    }
                }
                intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION |
                    Intent.FLAG_GRANT_WRITE_URI_PERMISSION | Intent.FLAG_GRANT_PERSISTABLE_URI_PERMISSION);
                activity.startActivityForResult(intent, PICK);
            } catch (Exception e) {
                fail(e);
            }
        });
    }

    String takeResult() {
        return answer.getAndSet(null);
    }

    private void complete(String key, String value) {
        try {
            answer.set(new JSONObject().put(key, value).toString());
        } catch (Exception e) {
            answer.set("{\"error\":\"Android file result encoding failed\"}");
        }
    }

    private void fail(Exception e) {
        complete("error", e.toString());
    }

    void result(int request, int result, Intent data) {
        if (request != PICK) return;
        if (result != Activity.RESULT_OK || data == null || data.getData() == null) {
            answer.set("{}");
            return;
        }
        final Uri uri = data.getData();
        final boolean save = saving;
        final boolean directory = folder;
        final String fallback = proposed;
        final String[] exts = allowed;
        final int flags = data.getFlags() &
            (Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_GRANT_WRITE_URI_PERMISSION);
        new Thread(() -> {
            try {
                if (directory) {
                    // A folder grant is used only for the paired export.
                    File dir = new File(activity.getCacheDir(), "export-" + java.util.UUID.randomUUID());
                    if (!dir.mkdir()) throw new IOException("Cannot stage paired export");
                    String name = fallback.replace('/', '_').replace('\\', '_');
                    File target = new File(dir, name);
                    if (!grants.edit().putString(target.getAbsolutePath(), uri.toString()).commit()) {
                        dir.delete();
                        throw new IOException("Cannot remember folder URI");
                    }
                    complete("path", target.getAbsolutePath());
                    return;
                }
                String name = displayName(uri, fallback);
                String ext = extension(name);
                if (!Arrays.asList(exts).contains(ext)) {
                    throw new IOException("Unsupported file extension: " + name);
                }
                // A provider can return a temporary grant. Imports still
                // work, but a later write will report the revoked grant.
                try {
                    activity.getContentResolver().takePersistableUriPermission(uri, flags);
                } catch (SecurityException ignored) { }
                File dir = new File(new File(activity.getFilesDir(), "documents"), digest(uri.toString()));
                if (!dir.isDirectory() && !dir.mkdirs()) throw new IOException("Cannot create document directory");
                File target = new File(dir, name);
                if (!save) target = importFile(uri, target);
                // Store the URI, not a guessed /sdcard path. Persist before
                // returning the local path to the editor.
                if (!grants.edit().putString(target.getAbsolutePath(), uri.toString()).commit()) {
                    throw new IOException("Cannot remember document URI");
                }
                complete("path", target.getAbsolutePath());
            } catch (Exception e) {
                fail(e);
            }
        }, "zigzag-document-import").start();
    }

    private String displayName(Uri uri, String fallback) {
        String name = fallback == null || fallback.isEmpty() ? "document" : fallback;
        try (Cursor cursor = activity.getContentResolver().query(uri,
                new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && cursor.getString(0) != null) {
                name = cursor.getString(0);
            }
        }
        // Never interpret provider metadata as a path.
        name = name.replace('/', '_').replace('\\', '_').replace('\u0000', '_');
        return name.equals(".") || name.equals("..") || name.isEmpty() ? "document" : name;
    }

    private static String extension(String name) {
        int dot = name.lastIndexOf('.');
        return dot < 0 ? "" : name.substring(dot + 1).toLowerCase(Locale.ROOT);
    }

    private static String digest(String uri) throws Exception {
        byte[] bytes = MessageDigest.getInstance("SHA-256").digest(uri.getBytes("UTF-8"));
        StringBuilder out = new StringBuilder();
        for (byte b : bytes) out.append(String.format(Locale.ROOT, "%02x", b & 255));
        return out.toString();
    }

    private File importFile(Uri uri, File target) throws IOException {
        File temp = File.createTempFile("import-", ".part", target.getParentFile());
        try {
            try (InputStream in = activity.getContentResolver().openInputStream(uri);
                 OutputStream out = Files.newOutputStream(temp.toPath())) {
                if (in == null) throw new IOException("Provider returned no input stream");
                copy(in, out, MAX_IMPORT);
            }
            return DocumentSnapshot.adopt(temp.toPath(), target.toPath()).toFile();
        } finally {
            temp.delete();
        }
    }

    /** Called on the Rust thread, never the UI thread. Empty means success. */
    String publish(String target, String source) {
        try {
            String raw = grants.getString(target, null);
            if (raw == null) throw new IOException("No document grant; use Save As");
            Uri uri = Uri.parse(raw);
            DocumentSnapshot.publish(new File(target).toPath(), new File(source).toPath(),
                () -> activity.getContentResolver().openInputStream(uri),
                () -> writeUri(uri, source));
            return "";
        } catch (Exception e) {
            return e.toString();
        }
    }

    /** Create a new pair, with a common unused basename. Never truncate an
     * existing machine file or its companion. Roll back only our own URIs. */
    String publishPair(String target, String companion) {
        Uri exp = null, inf = null;
        try {
            String raw = grants.getString(target, null);
            if (raw == null) throw new IOException("No folder grant");
            Uri tree = Uri.parse(raw);
            String id = DocumentsContract.getTreeDocumentId(tree);
            Uri parent = DocumentsContract.buildDocumentUriUsingTree(tree, id);
            Uri children = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id);
            Set<String> names = new HashSet<>();
            try (Cursor cursor = activity.getContentResolver().query(children,
                    new String[]{DocumentsContract.Document.COLUMN_DISPLAY_NAME}, null, null, null)) {
                if (cursor == null) throw new IOException("Cannot list destination folder");
                while (cursor.moveToNext()) {
                    String name = cursor.getString(0);
                    if (name != null) names.add(name.toLowerCase(Locale.ROOT));
                }
            }
            String name = new File(target).getName();
            String base = name.substring(0, name.length() - 4);
            String candidate = base;
            int n = 1;
            while (names.contains((candidate + ".exp").toLowerCase(Locale.ROOT)) ||
                   names.contains((candidate + ".inf").toLowerCase(Locale.ROOT))) {
                candidate = base + " (" + n++ + ")";
            }
            String expName = candidate + ".exp";
            String infName = candidate + ".inf";
            exp = DocumentsContract.createDocument(activity.getContentResolver(), parent, "application/octet-stream", expName);
            if (exp == null || !displayName(exp, "").equals(expName)) throw new IOException("Provider changed EXP filename");
            inf = DocumentsContract.createDocument(activity.getContentResolver(), parent, "application/octet-stream", infName);
            if (inf == null || !displayName(inf, "").equals(infName)) throw new IOException("Provider changed INF filename");
            writeUri(exp, target);
            writeUri(inf, companion);
            return new JSONObject().put("name", expName).toString();
        } catch (Exception e) {
            for (Uri created : new Uri[]{inf, exp}) {
                if (created != null) {
                    try { DocumentsContract.deleteDocument(activity.getContentResolver(), created); }
                    catch (Exception ignored) { }
                }
            }
            try { return new JSONObject().put("error", e.toString()).toString(); }
            catch (Exception ignored) { return "{}"; }
        } finally {
            grants.edit().remove(target).apply();
        }
    }

    private void writeUri(Uri uri, String source) throws IOException {
        try (InputStream in = Files.newInputStream(new File(source).toPath());
             OutputStream out = activity.getContentResolver().openOutputStream(uri, "wt")) {
            if (out == null) throw new IOException("Provider returned no output stream");
            copy(in, out, Long.MAX_VALUE);
            out.flush();
        }
    }

    private static void copy(InputStream in, OutputStream out, long limit) throws IOException {
        byte[] buffer = new byte[64 * 1024];
        long total = 0;
        int n;
        while ((n = in.read(buffer)) != -1) {
            total += n;
            if (total > limit) throw new IOException("Document is too large to import");
            out.write(buffer, 0, n);
        }
    }
}
