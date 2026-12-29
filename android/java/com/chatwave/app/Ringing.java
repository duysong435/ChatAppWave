package com.chatwave.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Person;
import android.content.Context;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.RingtoneManager;
import android.os.Build;
import java.util.ArrayDeque;
import java.util.Map;

/** The notification of a call that rings: it opens {@link RingActivity} over a locked screen. */
final class Ringing {
    static final String CALL = "call_id";
    static final String CONVERSATION = "conversation_id";
    static final String TITLE = "title";
    static final String BODY = "body";
    static final String UNTIL = "until";
    static final String USER = "user_id";
    static final String KEY = "key";
    static final String URL = "url";
    private static final String[] EXTRAS = {CALL, CONVERSATION, TITLE, BODY, USER, KEY, URL};

    private static final String CHANNEL = "ringing";
    private static final long LONGEST_MS = 60_000;

    /** Calls that were over, perhaps before word of them came. */
    private static final ArrayDeque<String> past = new ArrayDeque<>();

    private Ringing() {}

    /** Whether it rings now. */
    static synchronized boolean start(Context context, Map<String, String> data) {
        String id = data.get(CALL);
        String of = data.get(CONVERSATION);
        long left = left(data.get(UNTIL));
        if (of == null || left <= 0 || past.contains(id)) return false;
        channel(context);

        Intent page = new Intent(context, RingActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        Intent decline = new Intent(context, DeclineReceiver.class);
        for (String name : EXTRAS) {
            page.putExtra(name, data.get(name));
            decline.putExtra(name, data.get(name));
        }
        int number = id.hashCode();
        int flags = PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE;
        PendingIntent shown = PendingIntent.getActivity(context, number, page, flags);
        PendingIntent declined = PendingIntent.getBroadcast(context, number, decline, flags);
        PendingIntent answered = PendingIntent.getActivity(context, number + 1, app(context, id, of), flags);

        int icon = context.getResources().getIdentifier("ic_notification", "drawable", context.getPackageName());
        String title = data.get(TITLE) == null ? "ChatWave" : data.get(TITLE);
        Notification.Builder builder = new Notification.Builder(context, CHANNEL)
                .setSmallIcon(icon)
                .setContentTitle(title)
                .setContentText(data.get(BODY))
                .setCategory(Notification.CATEGORY_CALL)
                .setVisibility(Notification.VISIBILITY_PUBLIC)
                .setOngoing(true)
                .setTimeoutAfter(left)
                .setContentIntent(shown)
                .setFullScreenIntent(shown, true);
        if (Build.VERSION.SDK_INT >= 31) {
            Person caller = new Person.Builder().setName(title).setImportant(true).build();
            builder.setStyle(Notification.CallStyle.forIncomingCall(caller, declined, answered));
        } else {
            builder.addAction(new Notification.Action.Builder(null, "Từ chối", declined).build());
            builder.addAction(new Notification.Action.Builder(null, "Nghe", answered).build());
        }
        Notification notification = builder.build();
        // Rings until it goes.
        notification.flags |= Notification.FLAG_INSISTENT;
        // Not the conversation's tag, which its messages have: Android opens no page for a notification that changes.
        manager(context).notify(id, 0, notification);
        return manager(context).areNotificationsEnabled();
    }

    /** The call rings no more here: answered, declined or given up. */
    static synchronized void over(Context context, String id) {
        past.add(id);
        if (past.size() > 20) past.remove();
        manager(context).cancel(id, 0);
        RingActivity.over(id);
    }

    /** Opens the app, which answers the call ({@code push/android.rs}). */
    static Intent app(Context context, String id, String of) {
        Intent intent = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName());
        return intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK).putExtra(CONVERSATION, of).putExtra("answer", id);
    }

    private static long left(String until) {
        try {
            // A clock that is wrong must not keep it silent, nor ring on.
            long left = Long.parseLong(until) - System.currentTimeMillis();
            return left > LONGEST_MS ? LONGEST_MS : left;
        } catch (NumberFormatException e) {
            return LONGEST_MS;
        }
    }

    private static void channel(Context context) {
        NotificationChannel channel =
                new NotificationChannel(CHANNEL, "Cuộc gọi đến", NotificationManager.IMPORTANCE_HIGH);
        channel.setSound(RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE), new AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_NOTIFICATION_RINGTONE)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build());
        channel.enableVibration(true);
        channel.setVibrationPattern(new long[] {0, 800, 600, 800, 1800});
        channel.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
        manager(context).createNotificationChannel(channel);
    }

    private static NotificationManager manager(Context context) {
        return context.getSystemService(NotificationManager.class);
    }
}
