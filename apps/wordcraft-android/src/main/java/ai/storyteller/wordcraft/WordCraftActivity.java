package ai.storyteller.wordcraft;

import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.text.InputType;
import android.util.SparseBooleanArray;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.webkit.MimeTypeMap;
import android.widget.Toast;
import androidx.core.content.IntentCompat;
import androidx.core.graphics.Insets;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import com.google.androidgamesdk.GameActivity;
import com.google.androidgamesdk.gametextinput.State;
import java.io.IOException;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Android lifecycle and Storage Access Framework bridge. The document editor runs in Rust. */
public final class WordCraftActivity extends GameActivity {
    static {
        System.loadLibrary("wordcraft_android");
    }

    private static final int PICK_DOCUMENT = 1001;
    private static final int CANCELLED = 0;
    private static final int OPENED = 1;
    private static final int SAVED = 2;
    private static final int FAILED = 3;
    private final ExecutorService documentWorker = Executors.newSingleThreadExecutor();
    private final ArrayDeque<Intent> opensBeforeEditor = new ArrayDeque<>();
    private AndroidDocuments documents;
    private Pick pending;
    private boolean editorReady;
    private long keyboardContext;
    private String keyboardPrefix = "";
    private boolean settingKeyboardState;
    private boolean receivedKeyboardState;
    private boolean composing;

    private static final class Pick {
        final long id;
        final String name;
        final byte[] contents;
        final boolean document;

        Pick(long id, String name, boolean document, byte[] contents) {
            this.id = id;
            this.name = name;
            this.contents = contents;
            this.document = document;
        }
    }

    private native void attach();
    private native void detach();
    private native void documentResult(long id, int status, String text, byte[] contents);
    private native void openExternalDocument(String name, byte[] contents);
    private native void keyboardReset(long context);
    private native void keyboardText(long context, String text, int composingStart, int composingEnd);

    @Override
    protected InputEnabledSurfaceView createSurfaceView() {
        return new InputEnabledSurfaceView(this) {
            private final SparseBooleanArray editorKeys = new SparseBooleanArray();

            @Override
            public boolean onKeyPreIme(int keyCode, KeyEvent event) {
                // GameTextInput only knows the prefix at the caret. Let WordCraft navigate the document.
                if (event.getAction() == KeyEvent.ACTION_DOWN
                    && (editorKeys.get(keyCode) || (!composing && isEditorKey(keyCode, event)))
                    && WordCraftActivity.this.onKeyDown(keyCode, event)) {
                    editorKeys.put(keyCode, true);
                    return true;
                }
                if (event.getAction() == KeyEvent.ACTION_UP && editorKeys.get(keyCode)) {
                    editorKeys.delete(keyCode);
                    return WordCraftActivity.this.onKeyUp(keyCode, event);
                }
                return super.onKeyPreIme(keyCode, event);
            }

            @Override
            public void onWindowFocusChanged(boolean hasWindowFocus) {
                super.onWindowFocusChanged(hasWindowFocus);
                if (!hasWindowFocus) {
                    editorKeys.clear();
                }
            }
        };
    }

    private static boolean isEditorKey(int keyCode, KeyEvent event) {
        if ((event.getFlags() & KeyEvent.FLAG_SOFT_KEYBOARD) != 0) {
            return false;
        }
        return switch (keyCode) {
            case KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_DPAD_RIGHT,
                KeyEvent.KEYCODE_DPAD_UP, KeyEvent.KEYCODE_DPAD_DOWN,
                KeyEvent.KEYCODE_MOVE_HOME, KeyEvent.KEYCODE_MOVE_END,
                KeyEvent.KEYCODE_PAGE_UP, KeyEvent.KEYCODE_PAGE_DOWN,
                KeyEvent.KEYCODE_CTRL_LEFT, KeyEvent.KEYCODE_CTRL_RIGHT,
                KeyEvent.KEYCODE_SHIFT_LEFT, KeyEvent.KEYCODE_SHIFT_RIGHT,
                KeyEvent.KEYCODE_ALT_LEFT, KeyEvent.KEYCODE_ALT_RIGHT,
                KeyEvent.KEYCODE_TAB, KeyEvent.KEYCODE_ESCAPE, KeyEvent.KEYCODE_ENTER,
                KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_INSERT,
                KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_FORWARD_DEL -> true;
            default -> false;
        };
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        documents = new AndroidDocuments(getContentResolver());
        // GameActivity initializes android-activity's JavaVM during onCreate.
        attach();
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        WindowCompat.getInsetsController(getWindow(), getWindow().getDecorView()).setAppearanceLightStatusBars(true);
        View content = findViewById(android.R.id.content);
        ViewCompat.setOnApplyWindowInsetsListener(content, (view, windowInsets) -> {
            int types = WindowInsetsCompat.Type.systemBars() | WindowInsetsCompat.Type.displayCutout() | WindowInsetsCompat.Type.ime();
            Insets safe = windowInsets.getInsets(types);
            view.setPadding(safe.left, safe.top, safe.right, safe.bottom);
            return windowInsets;
        });
        ViewCompat.requestApplyInsets(content);
        EditorInfo info = getImeEditorInfo();
        info.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES;
        info.imeOptions = EditorInfo.IME_ACTION_NONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        setImeEditorInfo(info);
        receiveDocument(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        receiveDocument(intent);
    }

    // Called once Rust has installed the editor's file intake.
    public void startExternalOpens() {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) {
                return;
            }
            editorReady = true;
            while (!opensBeforeEditor.isEmpty()) {
                receiveDocument(opensBeforeEditor.removeFirst());
            }
        });
    }

    private void receiveDocument(Intent intent) {
        String action = intent.getAction();
        if (!Intent.ACTION_VIEW.equals(action) && !Intent.ACTION_SEND.equals(action)) {
            return;
        }
        if (!editorReady) {
            opensBeforeEditor.addLast(intent);
            return;
        }
        Uri uri;
        try {
            uri = Intent.ACTION_VIEW.equals(action) ? intent.getData()
                : IntentCompat.getParcelableExtra(intent, Intent.EXTRA_STREAM, Uri.class);
        } catch (RuntimeException error) {
            showExternalOpenError();
            return;
        }
        if (uri == null || !"content".equals(uri.getScheme())) {
            showExternalOpenError();
            return;
        }
        String fallback = "application/msword".equals(intent.getType()) ? "Document.doc" : "Document.docx";
        documentWorker.execute(() -> {
            try {
                String name = documents.displayName(uri, fallback);
                byte[] contents = documents.read(uri);
                openExternalDocument(name, contents);
            } catch (IOException | RuntimeException error) {
                showExternalOpenError();
            }
        });
    }

    private void showExternalOpenError() {
        runOnUiThread(() -> {
            if (!isFinishing() && !isDestroyed()) {
                Toast.makeText(this, R.string.external_open_error, Toast.LENGTH_LONG).show();
            }
        });
    }

    public void resetKeyboard(long context, String prefix) {
        runOnUiThread(() -> {
            keyboardContext = context;
            keyboardPrefix = prefix;
            receivedKeyboardState = false;
            applyKeyboardPrefix();
        });
    }

    private void applyKeyboardPrefix() {
        settingKeyboardState = true;
        composing = false;
        int cursor = keyboardPrefix.length();
        try {
            setTextInputState(new State(keyboardPrefix, cursor, cursor, -1, -1));
        } finally {
            settingKeyboardState = false;
        }
        keyboardReset(keyboardContext);
    }

    @Override
    public void onSoftwareKeyboardVisibilityChanged(boolean visible) {
        super.onSoftwareKeyboardVisibilityChanged(visible);
        if (visible && keyboardContext != 0 && !receivedKeyboardState) {
            // The input connection may have been created after the first editor focus.
            applyKeyboardPrefix();
        }
    }

    @Override
    public void stateChanged(State state, boolean dismissed) {
        if (!settingKeyboardState && keyboardContext != 0) {
            receivedKeyboardState = true;
            composing = state.composingRegionStart >= 0 && state.composingRegionEnd > state.composingRegionStart;
            keyboardText(keyboardContext, state.text, state.composingRegionStart, state.composingRegionEnd);
        }
    }

    @Override
    protected void onDestroy() {
        pending = null;
        opensBeforeEditor.clear();
        documentWorker.shutdown();
        super.onDestroy();
        detach();
    }

    public void showStartupError() {
        runOnUiThread(() -> Toast.makeText(getApplicationContext(), R.string.startup_error, Toast.LENGTH_LONG).show());
    }

    public void pickDocument(long id, String name, String extensions, boolean document, byte[] contents) {
        runOnUiThread(() -> {
            if (pending != null || isFinishing()) {
                documentResult(id, FAILED, "Close the current file picker and try again.", null);
                return;
            }
            boolean saving = contents != null;
            Intent intent = new Intent(saving ? Intent.ACTION_CREATE_DOCUMENT : Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            if (saving) {
                intent.setType(mime(name.substring(name.lastIndexOf('.') + 1)));
                intent.putExtra(Intent.EXTRA_TITLE, name);
            } else {
                intent.setType("*/*");
                // Some providers label DOCX and other files as application/octet-stream.
                // Keep those visible. WordCraft verifies the selected format after opening.
                if (!extensions.isEmpty()) {
                    String[] types = Arrays.stream(extensions.split(",")).map(WordCraftActivity::mime).distinct().toArray(String[]::new);
                    String[] accepted = Arrays.copyOf(types, types.length + 1);
                    accepted[types.length] = "application/octet-stream";
                    intent.putExtra(Intent.EXTRA_MIME_TYPES, accepted);
                }
            }
            pending = new Pick(id, name, document, contents);
            try {
                startActivityForResult(intent, PICK_DOCUMENT);
            } catch (RuntimeException error) {
                pending = null;
                documentResult(id, FAILED, "Android could not open the file picker.", null);
            }
        });
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != PICK_DOCUMENT || pending == null) {
            return;
        }
        Pick pick = pending;
        pending = null;
        Uri uri = data == null ? null : data.getData();
        if (result != RESULT_OK || uri == null) {
            documentResult(pick.id, CANCELLED, "", null);
            return;
        }
        boolean writable = (data.getFlags() & Intent.FLAG_GRANT_WRITE_URI_PERMISSION) != 0;
        documentWorker.execute(() -> finishPick(pick, uri, writable));
    }

    private void finishPick(Pick pick, Uri uri, boolean writable) {
        try {
            if (pick.contents != null) {
                documentResult(pick.id, SAVED, documents.create(pick.id, uri, pick.name, pick.contents), null);
            } else {
                String name = documents.displayName(uri, pick.name);
                byte[] bytes = documents.read(uri);
                String path = writable && pick.document ? documents.remember(pick.id, uri, name, bytes) : name;
                documentResult(pick.id, OPENED, path, bytes);
            }
        } catch (IOException | SecurityException error) {
            documentResult(pick.id, FAILED,
                pick.contents == null ? "The selected document could not be read or exceeds 32 MiB." : "Android could not save the document. Try another location.", null);
        }
    }

    public void updateDocument(long id, String handle, byte[] contents) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) {
                documentResult(id, FAILED, "The Android activity closed before saving.", null);
                return;
            }
            documentWorker.execute(() -> {
                try {
                    if (documents.update(handle, contents)) {
                        documentResult(id, SAVED, handle, null);
                    } else {
                        documentResult(id, FAILED, "The document changed outside WordCraft. Use Save As to keep your edits.", null);
                    }
                } catch (IOException | SecurityException error) {
                    documentResult(id, FAILED, "Android could not update the document. Use Save As to keep your edits.", null);
                }
            });
        });
    }

    private static String mime(String extension) {
        String type = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension.toLowerCase(Locale.ROOT));
        return type == null ? "application/octet-stream" : type;
    }
}
