package com.chatwave.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.content.Context;
import android.content.Intent;
import android.os.Build;
import android.os.Bundle;
import android.os.SystemClock;
import android.service.notification.StatusBarNotification;

/** The notification of a conversation's newest message, which can be answered on it. */
final class Messages {
    static final String MESSAGE = "message_id";
    static final String CONVERSATION = "conversation_id";
    static final String TITLE = "title";
    static final String BODY = "body";
    static final String ANSWERS = "answers";
    static final String USER = "user_id";
    static final String KEY = "key";
    static final String URL = "url";
    /** What {@link AnswerReceiver} is told in its intent's action. */
    static final String REPLY = "com.chatwave.app.REPLY";
    static final String READ = "com.chatwave.app.READ";
    /** The text typed on the notification. */
    static final String TEXT = "text";

    /** As {@code push/android.rs} has it. */
    private static final String CHANNEL = "messages";
    /** `Notification.FLAG_LIFETIME_EXTENDED_BY_DIRECT_REPLY`, which older SDKs lack. */
    private static final int KEPT_BY_REPLY = 0x00010000;

    private Messages() {}

    /** Shows a message; {@code unsent}: the answer to it that the server did not get. */
    static void show(Context context, Bundle message, String unsent) {
        String id = message.getString(MESSAGE);
        String conversation = message.getString(CONVERSATION);
        if (id == null || conversation == null) return;
        manager(context).createNotificationChannel(
                new NotificationChannel(CHANNEL, "Tin nhắn", NotificationManager.IMPORTANCE_HIGH));

        int number = conversation.hashCode();
        Intent app = context.getPackageManager().getLaunchIntentForPackage(context.getPackageName())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(CONVERSATION, conversation);
        int flags = PendingIntent.FLAG_UPDATE_CURRENT;
        String body = unsent == null ? message.getString(BODY) : "Chưa gửi được: " + unsent;
        Bundle extras = new Bundle();
        extras.putString(MESSAGE, id);
        Notification.Builder builder = new Notification.Builder(context, CHANNEL)
                .setSmallIcon(context.getResources().getIdentifier("ic_notification", "drawable", context.getPackageName()))
                .setContentTitle(message.getString(TITLE))
                .setContentText(body)
                .setStyle(new Notification.BigTextStyle().bigText(body))
                .setCategory(Notification.CATEGORY_MESSAGE)
                .setAutoCancel(true)
                .setOnlyAlertOnce(unsent != null)
                .addExtras(extras)
                .setContentIntent(PendingIntent.getActivity(context, number, app, flags | PendingIntent.FLAG_IMMUTABLE));
        if (!"".equals(message.getString(ANSWERS, ""))) {
            // The system writes the text into this one.
            int open = Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0;
            Notification.Action.Builder reply = new Notification.Action.Builder(
                            null, "Trả lời", PendingIntent.getBroadcast(context, number, to(context, REPLY, message), flags | open))
                    .addRemoteInput(new RemoteInput.Builder(TEXT).setLabel("Tin nhắn").build());
            // Not by whoever holds a locked phone.
            if (Build.VERSION.SDK_INT >= 31) reply.setAuthenticationRequired(true);
            builder.addAction(reply.build());
            builder.addAction(new Notification.Action.Builder(null, "Đã đọc", PendingIntent.getBroadcast(
                            context, number, to(context, READ, message), flags | PendingIntent.FLAG_IMMUTABLE))
                    .build());
        }
        // One per conversation, as the server names those that Firebase shows.
        manager(context).notify(conversation, 0, builder.build());
    }

    /**
     * Takes away the notification of a message that was answered, not that of a
     * newer one in its place. Waits a moment: not for the main thread.
     */
    static void dismiss(Context context, String conversation, String message) {
        Notification answered = shown(context, conversation, message);
        if (answered == null) return;
        // Since Android 15 one that was replied to stays, whoever cancels it,
        // until its app has posted it again.
        answered.flags &= ~KEPT_BY_REPLY;
        answered.flags |= Notification.FLAG_ONLY_ALERT_ONCE;
        manager(context).notify(conversation, 0, answered);
        SystemClock.sleep(300);
        if (shown(context, conversation, message) != null) manager(context).cancel(conversation, 0);
    }

    private static Notification shown(Context context, String conversation, String message) {
        for (StatusBarNotification shown : manager(context).getActiveNotifications()) {
            if (shown.getId() == 0 && conversation.equals(shown.getTag())
                    && message.equals(shown.getNotification().extras.getString(MESSAGE))) {
                return shown.getNotification();
            }
        }
        return null;
    }

    private static Intent to(Context context, String action, Bundle message) {
        return new Intent(context, AnswerReceiver.class).setAction(action).putExtras(message);
    }

    private static NotificationManager manager(Context context) {
        return context.getSystemService(NotificationManager.class);
    }
}
