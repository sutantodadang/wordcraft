package ai.storyteller.wordcraft;

import android.content.ContentResolver;
import android.database.Cursor;
import android.net.Uri;
import android.provider.OpenableColumns;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.HashMap;
import java.util.Map;

/** User-authorized save destinations. Access is serialized by the activity's document worker. */
final class AndroidDocuments {
    private static final int MAX_FILE_BYTES = 32 << 20;

    private final ContentResolver resolver;
    private final Map<String, Destination> destinations = new HashMap<>();

    private static final class Destination {
        final Uri uri;
        final byte[] fingerprint;

        Destination(Uri uri, byte[] fingerprint) {
            this.uri = uri;
            this.fingerprint = fingerprint;
        }
    }

    AndroidDocuments(ContentResolver resolver) {
        this.resolver = resolver;
    }

    String create(long id, Uri uri, String suggestedName, byte[] bytes) throws IOException {
        String name = displayName(uri, suggestedName);
        // The serialized bytes use the format selected before the picker opened.
        String extension = suggestedName.substring(Math.max(0, suggestedName.lastIndexOf('.')));
        if (!name.regionMatches(true, name.length() - extension.length(), extension, 0, extension.length())) {
            name = suggestedName;
        }
        write(uri, bytes);
        return remember(id, uri, name, bytes);
    }

    String remember(long id, Uri uri, String name, byte[] bytes) {
        String handle = "android-documents/" + id + "/" + name;
        destinations.put(handle, new Destination(uri, digest().digest(bytes)));
        return handle;
    }

    boolean update(String handle, byte[] bytes) throws IOException {
        Destination destination = destinations.get(handle);
        if (destination == null || !MessageDigest.isEqual(destination.fingerprint, fingerprint(destination.uri))) {
            return false;
        }
        write(destination.uri, bytes);
        destinations.put(handle, new Destination(destination.uri, digest().digest(bytes)));
        return true;
    }

    byte[] read(Uri uri) throws IOException {
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        read(uri, output, null);
        return output.toByteArray();
    }

    String displayName(Uri uri, String fallback) {
        try (Cursor cursor = resolver.query(uri, new String[] { OpenableColumns.DISPLAY_NAME }, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) {
                String name = cursor.getString(0);
                if (name != null && !name.isEmpty() && name.length() <= 255
                    && name.indexOf('/') < 0 && name.indexOf('\\') < 0 && !name.equals(".") && !name.equals("..")) {
                    return name;
                }
            }
        } catch (RuntimeException ignored) {
            // Some providers expose file data without display metadata.
        }
        return fallback.isEmpty() ? "Document.docx" : fallback;
    }

    private byte[] fingerprint(Uri uri) throws IOException {
        MessageDigest digest = digest();
        read(uri, null, digest);
        return digest.digest();
    }

    private void read(Uri uri, ByteArrayOutputStream output, MessageDigest digest) throws IOException {
        try (InputStream input = resolver.openInputStream(uri)) {
            if (input == null) {
                throw new IOException("The provider refused the input stream.");
            }
            byte[] buffer = new byte[16384];
            int size = 0;
            int count;
            while ((count = input.read(buffer)) != -1) {
                size += count;
                if (size > MAX_FILE_BYTES) {
                    throw new IOException("The selected file exceeds 32 MiB.");
                }
                if (output != null) {
                    output.write(buffer, 0, count);
                } else {
                    digest.update(buffer, 0, count);
                }
            }
        }
    }

    private void write(Uri uri, byte[] bytes) throws IOException {
        try (OutputStream output = resolver.openOutputStream(uri, "wt")) {
            if (output == null) {
                throw new IOException("The provider refused the output stream.");
            }
            output.write(bytes);
        }
    }

    private static MessageDigest digest() {
        try {
            return MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException error) {
            throw new IllegalStateException("Android must support SHA-256", error);
        }
    }
}
