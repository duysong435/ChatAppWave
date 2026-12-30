package com.chatwave.app;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.provider.MediaStore;
import android.util.Log;
import java.io.IOException;
import java.io.OutputStream;

/** Puts a file of text where the user finds it: in the device's downloads. */
public final class Export {
    private static final String TAG = "Wave";

    private Export() {}

    /** Whole or not at all. Before Android 10 it would need a permission for all files: not there. */
    public static boolean save(Context context, String name, byte[] text) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return false;
        ContentResolver files = context.getContentResolver();
        ContentValues about = new ContentValues();
        about.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        about.put(MediaStore.MediaColumns.MIME_TYPE, "text/plain");
        about.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri file = null;
        try {
            file = files.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
            if (file == null) return false;
            try (OutputStream out = files.openOutputStream(file)) {
                if (out == null) throw new IOException("no stream");
                out.write(text);
            }
            about.clear();
            about.put(MediaStore.MediaColumns.IS_PENDING, 0);
            files.update(file, about, null, null);
            return true;
        } catch (IOException | RuntimeException e) {
            Log.w(TAG, "a conversation was not saved", e);
            if (file != null) files.delete(file, null, null);
            return false;
        }
    }
}
