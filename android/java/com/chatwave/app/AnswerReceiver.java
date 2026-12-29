package com.chatwave.app;

import android.app.RemoteInput;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import java.nio.charset.StandardCharsets;
import java.util.UUID;

/** Answers a message from its notification, or says that it was read, without the app. */
public final class AnswerReceiver extends BroadcastReceiver {
    @Override
    public void onReceive(Context context, Intent intent) {
        Bundle message = intent.getExtras();
        if (message == null) return;
        String id = message.getString(Messages.MESSAGE);
        String conversation = message.getString(Messages.CONVERSATION);
        if (id == null || conversation == null) return;

        String text = null;
        if (Messages.REPLY.equals(intent.getAction())) {
            Bundle typed = RemoteInput.getResultsFromIntent(intent);
            CharSequence said = typed == null ? null : typed.getCharSequence(Messages.TEXT);
            text = said == null ? "" : said.toString().trim();
            if (text.isEmpty()) {
                // Shown again: it would wait for the answer for ever.
                Messages.show(context, message, null);
                return;
            }
        }
        String answer = text;
        PendingResult result = goAsync();
        new Thread(() -> {
            try {
                // The same text sent again after a failure is the same message.
                String sent = answer == null ? null
                        : UUID.nameUUIDFromBytes((id + answer).getBytes(StandardCharsets.UTF_8)).toString();
                boolean done = Server.answer(id, message.getString(Messages.USER), message.getString(Messages.KEY),
                        message.getString(Messages.URL), sent, answer);
                if (done) {
                    Messages.dismiss(context, conversation, id);
                } else if (answer != null) {
                    Messages.show(context, message, answer);
                }
            } finally {
                result.finish();
            }
        }).start();
    }
}
