package com.chatwave.app;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;

/** Declines a call without the app. */
public final class DeclineReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        String call = intent.getStringExtra(Ringing.CALL);
        if (call == null) return;
        Ringing.over(context, call);
        String user = intent.getStringExtra(Ringing.USER);
        String key = intent.getStringExtra(Ringing.KEY);
        String address = intent.getStringExtra(Ringing.URL);
        PendingResult result = goAsync();
        new Thread(() -> {
            try {
                Server.tell(call, user, key, address, true);
            } finally {
                result.finish();
            }
        }).start();
    }
}
