package com.chatwave.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import com.google.firebase.messaging.RemoteMessage;

/** The notification of a friend request that comes while the app is in front. */
final class Requests {
    static final String ASKER = "asker_id";

    /** As {@code push/android.rs} has it. */
    private static final String CHANNEL = "friends";

    private Requests() {}

    static void show(Context context, String asker, RemoteMessage.Notification request) {
        if (asker == null) return;
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        manager.createNotificationChannel(
                new NotificationChannel(CHANNEL, "Lời mời kết bạn", NotificationManager.IMPORTANCE_HIGH));
        Intent app = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(ASKER, asker);
        Notification shown = new Notification.Builder(context, CHANNEL)
                .setSmallIcon(context.getResources().getIdentifier("ic_notification", "drawable", context.getPackageName()))
                .setContentTitle(request.getTitle())
                .setContentText(request.getBody())
                .setCategory(Notification.CATEGORY_SOCIAL)
                .setAutoCancel(true)
                .setContentIntent(PendingIntent.getActivity(context, asker.hashCode(), app,
                        PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE))
                .build();
        // The tag and number that Firebase gives those it shows.
        manager.notify(asker, 0, shown);
    }
}
