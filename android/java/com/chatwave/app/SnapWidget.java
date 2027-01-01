package com.chatwave.app;

import android.app.AlarmManager;
import android.app.PendingIntent;
import android.appwidget.AppWidgetManager;
import android.appwidget.AppWidgetProvider;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.BitmapShader;
import android.graphics.Canvas;
import android.graphics.ImageDecoder;
import android.graphics.LinearGradient;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Build;
import android.text.TextPaint;
import android.text.TextUtils;
import android.util.Log;
import android.view.View;
import android.widget.RemoteViews;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;

/**
 * The widget with the latest picture a friend sent ({@code src/snaps.rs}). What it shows is kept, as the launcher asks
 * for it again after a restart: a small copy of the picture, and what is said of it.
 */
public final class SnapWidget extends AppWidgetProvider {
    private static final String TAG = "Wave";
    private static final String KEPT = "snap_widget";
    private static final String ID = "id";
    private static final String NAME = "name";
    private static final String BODY = "body";
    private static final String AT = "at";
    private static final String PICTURE = "snap_widget.jpg";
    /** So long a picture waits for who got it, as the server has it. */
    private static final long WAITS_MS = 24 * 60 * 60 * 1000L;
    /** So much later it may be off the widget: Android takes no less. */
    private static final long LATE_MS = 10 * 60 * 1000L;
    /** What the alarm says that goes off when it is over. */
    private static final String OVER = "com.chatwave.app.SNAP_OVER";
    /** In pixels: a launcher refuses widgets with large pictures. */
    private static final int SIDE = 640;
    private static final int CORNER = 96;

    @Override
    public void onUpdate(Context context, AppWidgetManager manager, int[] ids) {
        draw(context);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        if (OVER.equals(intent.getAction())) draw(context);
        else super.onReceive(context, intent);
    }

    /** For how long yet one that was sent then can be seen, in milliseconds. */
    static long left(long at) {
        return at == 0 ? WAITS_MS : Math.min(WAITS_MS, at + WAITS_MS - System.currentTimeMillis());
    }

    /** The snaps, in the app, from this one on; {@code ""}: from the latest. */
    static Intent open(Context context, String id) {
        return new Intent(Intent.ACTION_VIEW, Uri.parse("chatwave://snaps/" + id))
                .setPackage(context.getPackageName())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
    }

    /** Whether the launcher takes a widget that an app offers, and has none yet. */
    public static boolean canAdd(Context context) {
        AppWidgetManager manager = AppWidgetManager.getInstance(context);
        return manager != null && manager.isRequestPinAppWidgetSupported() && manager.getAppWidgetIds(name(context)).length == 0;
    }

    public static void add(Context context) {
        AppWidgetManager.getInstance(context).requestPinAppWidget(name(context), null, null);
    }

    /** What the app knows to be the latest. Not for the main thread. */
    public static synchronized void show(Context context, String id, String path, String name, String body, long at) {
        SharedPreferences kept = kept(context);
        if (id.equals(kept.getString(ID, null)) && name.equals(kept.getString(NAME, null)) && file(context).exists()) return;
        keep(context, id, square(new File(path)), name, body, at);
    }

    /** A push brought one: it shows unless there is a later one. */
    static synchronized void come(Context context, String id, Bitmap picture, String name, String body, long at) {
        if (at >= kept(context).getLong(AT, 0)) keep(context, id, picture, name, body, at);
    }

    /** Nothing to show: signed out, or no picture is left. */
    public static synchronized void clear(Context context) {
        if (!kept(context).contains(ID) && !file(context).exists()) return;
        kept(context).edit().clear().commit();
        file(context).delete();
        draw(context);
    }

    private static void keep(Context context, String id, Bitmap picture, String name, String body, long at) {
        if (picture == null) return;
        File part = new File(context.getNoBackupFilesDir(), PICTURE + ".part");
        try (OutputStream out = new FileOutputStream(part)) {
            picture.compress(Bitmap.CompressFormat.JPEG, 88, out);
        } catch (IOException e) {
            Log.w(TAG, "the widget's picture was not kept", e);
            return;
        }
        if (!part.renameTo(file(context))) return;
        kept(context).edit().putString(ID, id).putString(NAME, name).putString(BODY, body).putLong(AT, at).commit();
        draw(context);
    }

    /** In another language. */
    static void again(Context context) {
        draw(context);
    }

    private static synchronized void draw(Context context) {
        if (kept(context).contains(ID)) {
            long left = left(kept(context).getLong(AT, 0));
            if (left <= 0) {
                clear(context);
                return;
            }
            // The app may not run then. Not to the minute, which would need a permission.
            context.getSystemService(AlarmManager.class).setWindow(AlarmManager.RTC, System.currentTimeMillis() + left, LATE_MS,
                    PendingIntent.getBroadcast(context, 0, new Intent(OVER).setClass(context, SnapWidget.class),
                            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        }
        AppWidgetManager manager = AppWidgetManager.getInstance(context);
        // A device may have no widgets at all.
        if (manager == null || manager.getAppWidgetIds(name(context)).length == 0) return;
        RemoteViews views = new RemoteViews(context.getPackageName(), id(context, "layout", "snap_widget"));
        int image = id(context, "id", "snap_picture");
        int empty = id(context, "id", "snap_empty");
        SharedPreferences kept = kept(context);
        Bitmap picture = kept.contains(ID) ? BitmapFactory.decodeFile(file(context).getPath()) : null;
        if (picture != null) {
            String name = kept.getString(NAME, "");
            String body = kept.getString(BODY, "");
            views.setImageViewBitmap(image, dressed(picture, name, body));
            views.setContentDescription(image, Language.say(context, "Ảnh của ", "Picture by ") + name + (body.isEmpty() ? "" : ": " + body));
        }
        // The layout has it in the language of the phone.
        views.setTextViewText(empty, Language.say(context, "Ảnh bạn bè gửi sẽ hiện ở đây", "Pictures your friends send show here"));
        views.setViewVisibility(image, picture != null ? View.VISIBLE : View.GONE);
        views.setViewVisibility(empty, picture != null ? View.GONE : View.VISIBLE);
        // Behind the picture nothing is to show, whatever shape the launcher gives the widget.
        views.setInt(android.R.id.background, "setBackgroundResource", picture != null ? 0 : id(context, "drawable", "snap_empty"));
        views.setOnClickPendingIntent(android.R.id.background, PendingIntent.getActivity(
                context, 0, open(context, picture != null ? kept.getString(ID, "") : ""), PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        try {
            manager.updateAppWidget(name(context), views);
        } catch (RuntimeException e) {
            Log.w(TAG, "the widget was refused", e);
        }
    }

    /** With round corners, and on it who sent it and what they say. */
    private static Bitmap dressed(Bitmap picture, String name, String body) {
        Bitmap drawn = Bitmap.createBitmap(SIDE, SIDE, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(drawn);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        paint.setShader(new BitmapShader(picture, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP));
        canvas.drawRoundRect(0, 0, SIDE, SIDE, CORNER, CORNER, paint);
        paint.setShader(new LinearGradient(0, SIDE * 0.6f, 0, SIDE, 0x00000000, 0xB3000000, Shader.TileMode.CLAMP));
        canvas.drawRoundRect(0, 0, SIDE, SIDE, CORNER, CORNER, paint);
        TextPaint text = new TextPaint(Paint.ANTI_ALIAS_FLAG);
        text.setColor(0xFFFFFFFF);
        float room = SIDE - CORNER;
        float line = SIDE - 48;
        if (!body.isEmpty()) {
            text.setTextSize(44);
            canvas.drawText(cut(body.replace('\n', ' '), text, room), CORNER / 2f, line, text);
            line -= 56;
        }
        text.setTextSize(50);
        text.setTypeface(Typeface.DEFAULT_BOLD);
        canvas.drawText(cut(name, text, room), CORNER / 2f, line, text);
        return drawn;
    }

    private static String cut(String words, TextPaint paint, float room) {
        return TextUtils.ellipsize(words, paint, room, TextUtils.TruncateAt.END).toString();
    }

    /** The middle of a picture, as small as the widget needs; null if it is none. */
    static Bitmap square(File file) {
        try {
            Bitmap whole = Build.VERSION.SDK_INT >= 28 ? decode(file) : decodeOld(file);
            if (whole == null) return null;
            int side = Math.min(whole.getWidth(), whole.getHeight());
            Matrix scale = new Matrix();
            scale.setScale((float) SIDE / side, (float) SIDE / side);
            Bitmap cut = Bitmap.createBitmap(
                    whole, (whole.getWidth() - side) / 2, (whole.getHeight() - side) / 2, side, side, scale, true);
            return cut.getWidth() == SIDE && cut.getHeight() == SIDE ? cut : Bitmap.createScaledBitmap(cut, SIDE, SIDE, true);
        } catch (IOException | RuntimeException | OutOfMemoryError e) {
            Log.w(TAG, "not a picture for the widget", e);
            return null;
        }
    }

    /** Turned as its camera was held. */
    private static Bitmap decode(File file) throws IOException {
        return ImageDecoder.decodeBitmap(ImageDecoder.createSource(file), (decoder, about, source) -> {
            decoder.setAllocator(ImageDecoder.ALLOCATOR_SOFTWARE);
            decoder.setTargetSampleSize(sample(about.getSize().getWidth(), about.getSize().getHeight()));
        });
    }

    private static Bitmap decodeOld(File file) {
        BitmapFactory.Options options = new BitmapFactory.Options();
        options.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(file.getPath(), options);
        options.inJustDecodeBounds = false;
        options.inSampleSize = sample(options.outWidth, options.outHeight);
        return BitmapFactory.decodeFile(file.getPath(), options);
    }

    private static int sample(int width, int height) {
        return Math.max(1, Integer.highestOneBit(Math.max(1, Math.min(width, height) / SIDE)));
    }

    private static int id(Context context, String type, String name) {
        return context.getResources().getIdentifier(name, type, context.getPackageName());
    }

    private static ComponentName name(Context context) {
        return new ComponentName(context, SnapWidget.class);
    }

    private static File file(Context context) {
        return new File(context.getNoBackupFilesDir(), PICTURE);
    }

    private static SharedPreferences kept(Context context) {
        return context.getSharedPreferences(KEPT, Context.MODE_PRIVATE);
    }
}
