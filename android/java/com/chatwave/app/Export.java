package com.chatwave.app;

import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.net.Uri;
import android.os.Build;
import android.os.Environment;
import android.provider.MediaStore;
import android.util.Log;
import java.io.IOException;
import java.io.OutputStream;

/** Puts a file where the user finds it: a picture in the gallery, any other in the downloads. */
public final class Export {
    private static final String TAG = "Wave";

    private Export() {}

    /** Whole or not at all. Before Android 10 it would need a permission for all files: not there. */
    public static boolean save(Context context, String name, String mime, byte[] bytes) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) return false;
        ContentResolver files = context.getContentResolver();
        ContentValues about = new ContentValues();
        about.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
        about.put(MediaStore.MediaColumns.MIME_TYPE, mime);
        boolean picture = mime.startsWith("image/");
        if (picture) about.put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_PICTURES + "/Wave");
        about.put(MediaStore.MediaColumns.IS_PENDING, 1);
        Uri file = null;
        try {
            file = files.insert(
                    picture ? MediaStore.Images.Media.EXTERNAL_CONTENT_URI : MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
            if (file == null) return false;
            try (OutputStream out = files.openOutputStream(file)) {
                if (out == null) throw new IOException("no stream");
                out.write(bytes);
            }
            about.clear();
            about.put(MediaStore.MediaColumns.IS_PENDING, 0);
            files.update(file, about, null, null);
            return true;
        } catch (IOException | RuntimeException e) {
            Log.w(TAG, "a file was not saved", e);
            if (file != null) files.delete(file, null, null);
            return false;
        }
    }
}
