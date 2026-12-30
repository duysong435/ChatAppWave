package com.chatwave.app;

import android.app.ActivityManager;
import android.os.Bundle;
import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;
import java.util.Map;

/**
 * Hears the calls and messages that the Edge Function {@code push} sends as data, also while the app is closed,
 * and friend requests while it is in front: otherwise Firebase shows those.
 */
public final class PushService extends FirebaseMessagingService {
    @Override
    public void onMessageReceived(RemoteMessage message) {
        Map<String, String> data = message.getData();
        String type = data.get("type");
        String call = data.get("call_id");
        if (type == null) return;
        if (type.equals("message") && !inFront()) {
            Bundle shown = new Bundle();
            data.forEach(shown::putString);
            Messages.show(this, shown, null);
        } else if (type.equals("friend_request") && message.getNotification() != null) {
            Requests.show(this, data.get(Requests.ASKER), message.getNotification());
        } else if (type.equals("call_over") && call != null) {
            Ringing.over(this, call);
        } else if (type.equals("call") && call != null && !inFront()) {
            // The one who calls hears whether it rings.
            if (Ringing.start(this, data)) {
                Server.tell(call, data.get(Ringing.USER), data.get(Ringing.KEY), data.get(Ringing.URL), false);
            }
        }
    }

    /** The app, when the user looks at it, shows and rings by itself. */
    private static boolean inFront() {
        ActivityManager.RunningAppProcessInfo state = new ActivityManager.RunningAppProcessInfo();
        ActivityManager.getMyMemoryState(state);
        return state.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
    }
}
