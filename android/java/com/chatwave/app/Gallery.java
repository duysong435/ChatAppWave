package com.chatwave.app;

import android.content.ContentResolver;
import android.content.ContentUris;
import android.content.Context;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ImageDecoder;
import android.graphics.Matrix;
import android.net.Uri;
import android.os.Build;
import android.provider.MediaStore;
import android.util.Log;
import android.util.Size;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * The pictures and videos on the device, newest first: what they are, a small
 * picture of each, and a copy to send. Nothing here is for the main thread.
 */
public final class Gallery {
    private static final String TAG = "Wave";
    private static final Uri FILES = MediaStore.Files.getContentUri("external");
    private static final String KIND = MediaStore.Files.FileColumns.MEDIA_TYPE;
    private static final int IMAGE = MediaStore.Files.FileColumns.MEDIA_TYPE_IMAGE;
    private static final int VIDEO = MediaStore.Files.FileColumns.MEDIA_TYPE_VIDEO;

    private Gallery() {}

    /**
     * At most `most` lines of an id, whether it is a video (1), its milliseconds, its
     * bytes, its type and its name, between tabs; null when they cannot be read.
     */
    public static String[] list(Context context, int most) {
        // Before Android 10 only the table of videos knows how long they are.
        boolean timed = Build.VERSION.SDK_INT >= 29;
        String[] columns = {
            MediaStore.MediaColumns._ID, KIND, timed ? "duration" : "0", MediaStore.MediaColumns.SIZE,
            MediaStore.MediaColumns.MIME_TYPE, MediaStore.MediaColumns.DISPLAY_NAME,
        };
        List<String> lines = new ArrayList<>();
        try (Cursor cursor = context.getContentResolver().query(FILES, columns, KIND + " IN (" + IMAGE + "," + VIDEO + ")",
                null, MediaStore.MediaColumns.DATE_ADDED + " DESC, " + MediaStore.MediaColumns._ID + " DESC")) {
            if (cursor == null) return null;
            while (lines.size() < most && cursor.moveToNext()) {
                lines.add(cursor.getLong(0) + "\t" + (cursor.getInt(1) == VIDEO ? 1 : 0) + "\t" + cursor.getLong(2) + "\t"
                        + cursor.getLong(3) + "\t" + text(cursor, 4) + "\t" + text(cursor, 5));
            }
        } catch (RuntimeException e) {
            Log.w(TAG, "the pictures on the device cannot be listed", e);
            return null;
        }
        return lines.toArray(new String[0]);
    }

    private static String text(Cursor cursor, int column) {
        String text = cursor.getString(column);
        return text == null ? "" : text.replaceAll("[\\t\\r\\n]", " ");
    }

    private static Uri uri(long id, boolean video) {
        return ContentUris.withAppendedId(
                video ? MediaStore.Video.Media.EXTERNAL_CONTENT_URI : MediaStore.Images.Media.EXTERNAL_CONTENT_URI, id);
    }

    /** Writes a picture about `side` pixels wide to `to`. Whether there is one. */
    public static boolean thumbnail(Context context, long id, boolean video, int side, String to) {
        try {
            ContentResolver resolver = context.getContentResolver();
            Bitmap small;
            if (Build.VERSION.SDK_INT >= 29) {
                small = resolver.loadThumbnail(uri(id, video), new Size(side, side), null);
            } else if (video) {
                small = MediaStore.Video.Thumbnails.getThumbnail(resolver, id, MediaStore.Video.Thumbnails.MINI_KIND, null);
            } else {
                small = decode(resolver, uri(id, false), side);
            }
            return small != null && write(small, Bitmap.CompressFormat.JPEG, 80, to);
        } catch (IOException | RuntimeException | OutOfMemoryError e) {
            Log.w(TAG, "no small picture of " + id, e);
            return false;
        }
    }

    /**
     * Writes picture `id` to `to`, its longer side at most `side` pixels, without what the
     * camera wrote into it, as where it was taken. Its type, width and height between
     * tabs; null when that fails.
     */
    public static String picture(Context context, long id, int side, int quality, long most, String to) {
        try {
            ContentResolver resolver = context.getContentResolver();
            Uri uri = uri(id, false);
            String type = resolver.getType(uri);
            if ("image/gif".equals(type)) {
                // It may move, which a picture made from it does not.
                BitmapFactory.Options bounds = new BitmapFactory.Options();
                bounds.inJustDecodeBounds = true;
                try (InputStream in = resolver.openInputStream(uri)) {
                    BitmapFactory.decodeStream(in, null, bounds);
                }
                if (bounds.outWidth <= 0 || !copy(resolver, uri, most, to)) return null;
                return type + "\t" + bounds.outWidth + "\t" + bounds.outHeight;
            }
            Bitmap bitmap = decode(resolver, uri, side);
            if (bitmap == null) return null;
            // What shows through would be black in a JPEG.
            boolean png = bitmap.hasAlpha() && !"image/jpeg".equals(type);
            Bitmap.CompressFormat format = png ? Bitmap.CompressFormat.PNG : Bitmap.CompressFormat.JPEG;
            int width = bitmap.getWidth(), height = bitmap.getHeight();
            if (!write(bitmap, format, quality, to)) return null;
            return (png ? "image/png" : "image/jpeg") + "\t" + width + "\t" + height;
        } catch (IOException | RuntimeException | OutOfMemoryError e) {
            Log.w(TAG, "picture " + id + " cannot be read", e);
            new File(to).delete();
            return null;
        }
    }

    /** Copies video `id` to `to`, unless it has more than `most` bytes. Whether that worked. */
    public static boolean video(Context context, long id, long most, String to) {
        try {
            return copy(context.getContentResolver(), uri(id, true), most, to);
        } catch (IOException | RuntimeException e) {
            Log.w(TAG, "video " + id + " cannot be read", e);
            new File(to).delete();
            return false;
        }
    }

    /** The picture upright, its longer side at most `side` pixels. */
    private static Bitmap decode(ContentResolver resolver, Uri uri, int side) throws IOException {
        if (Build.VERSION.SDK_INT >= 28) {
            return ImageDecoder.decodeBitmap(ImageDecoder.createSource(resolver, uri), (decoder, info, source) -> {
                decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
                int width = info.getSize().getWidth(), height = info.getSize().getHeight();
                double scale = (double) side / Math.max(width, height);
                if (scale < 1) {
                    decoder.setTargetSize(Math.max(1, (int) Math.round(width * scale)), Math.max(1, (int) Math.round(height * scale)));
                }
            });
        }
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        try (InputStream in = resolver.openInputStream(uri)) {
            BitmapFactory.decodeStream(in, null, options);
        }
        int longer = Math.max(options.outWidth, options.outHeight);
        if (longer <= 0) return null;
        options.inJustDecodeBounds = false;
        options.inSampleSize = 1;
        while (longer / (options.inSampleSize * 2) >= side) options.inSampleSize *= 2;
        Bitmap bitmap;
        try (InputStream in = resolver.openInputStream(uri)) {
            bitmap = BitmapFactory.decodeStream(in, null, options);
        }
        if (bitmap == null) return null;
        Matrix matrix = new Matrix();
        matrix.setRotate(turned(resolver, uri));
        float scale = Math.min(1f, (float) side / Math.max(bitmap.getWidth(), bitmap.getHeight()));
        matrix.postScale(scale, scale);
        return Bitmap.createBitmap(bitmap, 0, 0, bitmap.getWidth(), bitmap.getHeight(), matrix, true);
    }

    private static int turned(ContentResolver resolver, Uri uri) {
        try (Cursor cursor = resolver.query(uri, new String[] {MediaStore.Images.ImageColumns.ORIENTATION}, null, null, null)) {
            return cursor != null && cursor.moveToFirst() ? cursor.getInt(0) : 0;
        }
    }

    private static boolean write(Bitmap bitmap, Bitmap.CompressFormat format, int quality, String to) throws IOException {
        try (OutputStream out = new FileOutputStream(to)) {
            return bitmap.compress(format, quality, out);
        } finally {
            bitmap.recycle();
        }
    }

    private static boolean copy(ContentResolver resolver, Uri uri, long most, String to) throws IOException {
        long copied = 0;
        try (InputStream in = resolver.openInputStream(uri); OutputStream out = new FileOutputStream(to)) {
            if (in == null) return false;
            byte[] buffer = new byte[256 * 1024];
            for (int n; (n = in.read(buffer)) > 0; ) {
                copied += n;
                if (copied > most) break;
                out.write(buffer, 0, n);
            }
        }
        if (copied > 0 && copied <= most) return true;
        new File(to).delete();
        return false;
    }
}
