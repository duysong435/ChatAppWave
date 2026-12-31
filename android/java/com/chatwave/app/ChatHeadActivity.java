package com.chatwave.app;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import com.longbridge.nsh.NshView;

/**
 * What a bubble holds: the app a second time, which shows one conversation only. It finds out which through
 * {@link ChatHead#of} ({@code src/chat_head.rs}).
 */
public final class ChatHeadActivity extends Activity {
    private NshView view;
    private String conversation;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Intent intent = getIntent();
        conversation = intent == null ? null : intent.getStringExtra(Messages.CONVERSATION);
        if (conversation == null) {
            finish();
            return;
        }
        // Before the app in it starts, which asks.
        ChatHead.opened();
        view = new NshView(this);
        setContentView(view);
        view.runRustApp("nsh");
    }

    String conversation() {
        return conversation;
    }

    @Override
    protected void onResume() {
        super.onResume();
        ChatHead.shows(conversation);
    }

    @Override
    protected void onPause() {
        ChatHead.hides(conversation);
        super.onPause();
    }

    /** Android 12 and older: the app gets the back button first. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        if (view == null || !view.handleBack()) super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        if (view != null) view.destroy();
        super.onDestroy();
    }
}
