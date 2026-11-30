package org.zigzag.experimental;

import android.app.NativeActivity;
import android.content.Intent;
import android.graphics.Insets;
import android.os.Build;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;

/** Android window integration; the editor and renderer remain Rust. */
public final class StudioActivity extends NativeActivity {
    static { System.loadLibrary("zigzag_android"); }

    private FileBridge files;

    private static native void updateInsets(int left, int top, int right, int bottom);

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        files = new FileBridge(this);
        View decor = getWindow().getDecorView();
        decor.setOnApplyWindowInsetsListener((view, insets) -> {
            publishInsets(insets);
            return view.onApplyWindowInsets(insets);
        });
        decor.requestApplyInsets();
    }

    // Called from the Rust event-loop thread; FileBridge posts the picker
    // to Android's UI thread and performs the import on a worker.
    public void beginFilePicker(boolean save, boolean directory, String name, String extensions) {
        files.begin(save, directory, name, extensions);
    }

    public String takeFilePickerResult() {
        return files.takeResult();
    }

    public String publishDocument(String target, String source) {
        return files.publish(target, source);
    }

    public String publishPair(String target, String companion) {
        return files.publishPair(target, companion);
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (files != null) files.result(request, result, data);
    }

    private void publishInsets(WindowInsets insets) {
        // Stable bars avoid moving the tools as transient system UI appears.
        if (Build.VERSION.SDK_INT >= 30) {
            Insets safe = insets.getInsetsIgnoringVisibility(
                WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            updateInsets(safe.left, safe.top, safe.right, safe.bottom);
        } else {
            updateInsets(insets.getStableInsetLeft(), insets.getStableInsetTop(),
                insets.getStableInsetRight(), insets.getStableInsetBottom());
        }
    }
}
