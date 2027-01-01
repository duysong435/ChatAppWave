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

    /** As the server names it to Firebase, so it cannot change with the user's choice of sounds. */
    private static final String CHANNEL = "friends";

    private Requests() {}

    /** Making a channel that exists changes nothing the user set, only its name. */
    static void channel(Context context) {
        NotificationChannel channel = new NotificationChannel(
                CHANNEL, Language.say(context, "Lời mời kết bạn", "Friend requests"), NotificationManager.IMPORTANCE_HIGH);
        Sounds.own(channel, context);
        context.getSystemService(NotificationManager.class).createNotificationChannel(channel);
    }

    static void show(Context context, String asker, RemoteMessage.Notification request) {
        if (asker == null) return;
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        channel(context);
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
        Sounds.heard();
    }
}
