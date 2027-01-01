package com.chatwave.app;

import android.app.Notification;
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

    /** `Notification.FLAG_LIFETIME_EXTENDED_BY_DIRECT_REPLY`, which older SDKs lack. */
    private static final int KEPT_BY_REPLY = 0x00010000;

    private Messages() {}

    /** Shows a message; {@code unsent}: the answer to it that the server did not get. */
    static void show(Context context, Bundle message, String unsent) {
        String id = message.getString(MESSAGE);
        String conversation = message.getString(CONVERSATION);
        if (id == null || conversation == null) return;

        int number = conversation.hashCode();
        Intent app = ChatHead.app(context, conversation);
        int flags = PendingIntent.FLAG_UPDATE_CURRENT;
        String body = unsent == null ? message.getString(BODY) : Language.say(context, "Chưa gửi được: ", "Not sent: ") + unsent;
        Bundle extras = new Bundle();
        extras.putString(MESSAGE, id);
        Notification.Builder builder = new Notification.Builder(context, Sounds.channel(context, Sounds.MESSAGES, conversation))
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
                            null, Language.say(context, "Trả lời", "Reply"), PendingIntent.getBroadcast(context, number, to(context, REPLY, message), flags | open))
                    .addRemoteInput(new RemoteInput.Builder(TEXT).setLabel(Language.say(context, "Tin nhắn", "Message")).build());
            // Not by whoever holds a locked phone.
            if (Build.VERSION.SDK_INT >= 31) reply.setAuthenticationRequired(true);
            builder.addAction(reply.build());
            builder.addAction(new Notification.Action.Builder(null, Language.say(context, "Đã đọc", "Mark as read"), PendingIntent.getBroadcast(
                            context, number, to(context, READ, message), flags | PendingIntent.FLAG_IMMUTABLE))
                    .build());
            ChatHead.dress(context, builder, conversation, message.getString(TITLE), body, false);
        }
        // One per conversation, as the server names those that Firebase shows.
        manager(context).notify(conversation, 0, builder.build());
        if (unsent == null) Sounds.heard();
    }

    /**
     * Takes away the notification of a message that was answered, not that of a
     * newer one in its place. A bubble stays, without it. Waits a moment: not for the main thread.
     */
    static void dismiss(Context context, String conversation, String message) {
        Notification answered = shown(context, conversation, message);
        if (answered == null) return;
        // Since Android 15 one that was replied to stays, whoever cancels it,
        // until its app has posted it again.
        answered.flags &= ~KEPT_BY_REPLY;
        answered.flags |= Notification.FLAG_ONLY_ALERT_ONCE;
        if (ChatHead.isBubble(answered)) {
            manager(context).notify(conversation, 0, ChatHead.onlyBubble(context, answered));
            return;
        }
        manager(context).notify(conversation, 0, answered);
        SystemClock.sleep(300);
        if (shown(context, conversation, message) != null) manager(context).cancel(conversation, 0);
    }

    private static Notification shown(Context context, String conversation, String message) {
        Notification shown = shown(context, conversation);
        return shown != null && message.equals(shown.extras.getString(MESSAGE)) ? shown : null;
    }

    /** The notification of a conversation, whatever message it is about. */
    static Notification shown(Context context, String conversation) {
        for (StatusBarNotification shown : manager(context).getActiveNotifications()) {
            if (shown.getId() == 0 && conversation.equals(shown.getTag())) return shown.getNotification();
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
