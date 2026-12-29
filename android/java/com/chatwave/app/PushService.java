package com.chatwave.app;

import android.app.ActivityManager;
import com.google.firebase.messaging.FirebaseMessagingService;
import com.google.firebase.messaging.RemoteMessage;
import java.util.Map;

/**
 * Hears the calls that the Edge Function {@code push} sends as data, also while the app is closed. Notifications of
 * messages do not come here: Firebase shows them.
 */
public final class PushService extends FirebaseMessagingService {
    @Override
    public void onMessageReceived(RemoteMessage message) {
        Map<String, String> data = message.getData();
        String type = data.get("type");
        String call = data.get("call_id");
        if (type == null || call == null) return;
        if (type.equals("call_over")) {
            Ringing.over(this, call);
        } else if (type.equals("call") && !inFront()) {
            // The one who calls hears whether it rings.
            if (Ringing.start(this, data)) {
                Server.tell(call, data.get(Ringing.USER), data.get(Ringing.KEY), data.get(Ringing.URL), false);
            }
        }
    }

    /** The app, when the user looks at it, rings by itself. */
    private static boolean inFront() {
        ActivityManager.RunningAppProcessInfo state = new ActivityManager.RunningAppProcessInfo();
        ActivityManager.getMyMemoryState(state);
        return state.importance == ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
    }
}
