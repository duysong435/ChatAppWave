package com.chatwave.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.graphics.Bitmap;
import android.util.Log;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.Map;

/** A picture that a friend sent on the spot: onto the widget at once, and as a notification. */
final class Snaps {
    private static final String TAG = "Wave";
    private static final String CHANNEL = "snaps";
    /** Android lets a push work for some twenty seconds. */
    private static final int TIMEOUT_MS = 8_000;
    /** As the server takes at most. */
    private static final long MOST_BYTES = 25L * 1024 * 1024;

    private Snaps() {}

    /** Making a channel that exists changes nothing the user set, only its name. */
    static void channel(Context context) {
        NotificationChannel channel = new NotificationChannel(
                CHANNEL, Language.say(context, "Ảnh nhanh", "Quick pictures"), NotificationManager.IMPORTANCE_HIGH);
        Sounds.own(channel, context);
        context.getSystemService(NotificationManager.class).createNotificationChannel(channel);
    }

    /** Not for the main thread: it fetches the picture. */
    static void come(Context context, Map<String, String> data, boolean seen) {
        String id = data.get("snap_id");
        String title = data.get("title");
        if (id == null || title == null) return;
        String said = data.getOrDefault("body", "");
        String address = data.getOrDefault("picture", "");
        Bitmap picture = address.startsWith("https://") ? fetch(context, address) : null;
        long at = number(data.get("at"));
        if (picture != null) SnapWidget.come(context, id, picture, title, said, at);
        if (seen || !data.getOrDefault("quiet", "").isEmpty()) return;

        channel(context);
        // Without an address nothing is to be said of whose it is, or it could not be made.
        String words = said.isEmpty() ? Language.say(context, "📸 Có ảnh nhanh mới", "📸 New quick picture") : "📸 " + said;
        Notification.Builder builder = new Notification.Builder(context, CHANNEL)
                .setSmallIcon(context.getResources().getIdentifier("ic_notification", "drawable", context.getPackageName()))
                .setContentTitle(title)
                .setContentText(words)
                .setCategory(Notification.CATEGORY_SOCIAL)
                .setAutoCancel(true)
                // Until nobody can see it any more.
                .setTimeoutAfter(Math.max(1, SnapWidget.left(at)))
                .setContentIntent(PendingIntent.getActivity(context, 0, SnapWidget.open(context, id),
                        PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        if (picture != null) {
            builder.setLargeIcon(picture)
                    .setStyle(new Notification.BigPictureStyle().bigPicture(picture).setSummaryText(words));
        }
        // By its id, as the app takes away the one of a picture that was seen.
        context.getSystemService(NotificationManager.class).notify(id, 0, builder.build());
        Sounds.heard();
    }

    private static long number(String text) {
        try {
            return Long.parseLong(text);
        } catch (NumberFormatException e) {
            return 0;
        }
    }

    /** The picture, as the widget has it; null when it cannot be had. */
    private static Bitmap fetch(Context context, String address) {
        File file = null;
        try {
            file = File.createTempFile("snap", null, context.getCacheDir());
            HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
            try {
                connection.setConnectTimeout(TIMEOUT_MS);
                connection.setReadTimeout(TIMEOUT_MS);
                if (connection.getResponseCode() != 200) {
                    Log.w(TAG, "a snap was refused: " + connection.getResponseCode());
                    return null;
                }
                try (InputStream in = connection.getInputStream(); OutputStream out = new FileOutputStream(file)) {
                    byte[] part = new byte[16 * 1024];
                    long all = 0;
                    for (int read; (read = in.read(part)) > 0; ) {
                        all += read;
                        if (all > MOST_BYTES) return null;
                        out.write(part, 0, read);
                    }
                }
            } finally {
                connection.disconnect();
            }
            return SnapWidget.square(file);
        } catch (IOException | RuntimeException e) {
            Log.w(TAG, "a snap was not fetched", e);
            return null;
        } finally {
            if (file != null) file.delete();
        }
    }
}
