package com.chatwave.app;

import android.app.ActivityManager;
import android.os.Bundle;
import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;
import java.util.Map;

/**
 * Hears the calls and messages that the Edge Function {@code push} sends as data, also while the app is closed,
 * the pictures friends send on the spot, and friend requests while it is in front: otherwise Firebase shows those.
 */
public final class PushService extends FirebaseMessagingService {
    @Override
    public void onMessageReceived(RemoteMessage message) {
        Map<String, String> data = message.getData();
        String type = data.get("type");
        String call = data.get("call_id");
        if (type == null) return;
        if (type.equals("message") && !seen(data.get(Messages.CONVERSATION))) {
            Bundle shown = new Bundle();
            data.forEach(shown::putString);
            Messages.show(this, shown, null);
        } else if (type.equals("snap")) {
            Snaps.come(this, data, appShows());
        } else if (type.equals("friend_request") && message.getNotification() != null) {
            Requests.show(this, data.get(Requests.ASKER), message.getNotification());
        } else if (type.equals("call_over") && call != null) {
            Ringing.over(this, call);
        } else if (type.equals("call") && call != null && !appShows()) {
            // The one who calls hears whether it rings.
            if (Ringing.start(this, data)) {
                Server.tell(call, data.get(Ringing.USER), data.get(Ringing.KEY), data.get(Ringing.URL), false);
            }
        }
    }

    /** Whether the user sees a message come by itself. An open bubble shows those of its own conversation. */
    private static boolean seen(String conversation) {
        String head = ChatHead.shown();
        return head == null ? inFront() : head.equals(conversation);
    }

    /** Whether the app rings and shows pictures by itself. A bubble does not, but the app may be behind it. */
    private static boolean appShows() {
        return ChatHead.shown() == null ? inFront() : ChatHead.appSeen();
    }

    /** The app, when the user looks at it, shows and rings by itself. */
    private static boolean inFront() {
        ActivityManager.RunningAppProcessInfo state = new ActivityManager.RunningAppProcessInfo();
        ActivityManager.getMyMemoryState(state);
        return state.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
    }
}
