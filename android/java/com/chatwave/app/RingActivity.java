package com.chatwave.app;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Who calls, over the whole screen, also while it is locked. */
public final class RingActivity extends Activity {
    private static final int DARK = 0xFF0B1F1D;
    private static final int RED = 0xFFDC2626;
    private static final int GREEN = 0xFF16A34A;

    private static final Handler main = new Handler(Looper.getMainLooper());
    /** The one there is; main thread. */
    private static RingActivity shown;

    private String call;

    /** The call is over; any thread. */
    static void over(String id) {
        main.post(() -> {
            if (shown != null && id.equals(shown.call)) shown.finishAndRemoveTask();
        });
    }

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        shown = this;
        show(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        show(intent);
    }

    @Override
    protected void onDestroy() {
        if (shown == this) shown = null;
        super.onDestroy();
    }

    private void show(Intent intent) {
        call = intent.getStringExtra(Ringing.CALL);
        if (call == null) {
            finishAndRemoveTask();
            return;
        }
        getWindow().setStatusBarColor(DARK);
        getWindow().setNavigationBarColor(DARK);
        LinearLayout page = column();
        page.setBackgroundColor(DARK);
        page.setPadding(dp(24), dp(96), dp(24), dp(72));
        page.addView(text(intent.getStringExtra(Ringing.TITLE), 30));
        TextView what = text(intent.getStringExtra(Ringing.BODY), 17);
        what.setAlpha(0.75f);
        what.setPadding(0, dp(10), 0, 0);
        page.addView(what);
        page.addView(new View(this), new LinearLayout.LayoutParams(0, 0, 1));
        LinearLayout buttons = new LinearLayout(this);
        buttons.addView(button(Language.say(this, "Từ chối", "Decline"), "✕", RED, this::decline), half());
        buttons.addView(button(Language.say(this, "Nghe", "Answer"), "✆", GREEN, this::answer), half());
        page.addView(buttons, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        setContentView(page);
    }

    private void decline() {
        sendBroadcast(new Intent(this, DeclineReceiver.class).putExtras(getIntent()));
        finishAndRemoveTask();
    }

    /** The call itself is in the app, which the phone's lock covers. */
    private void answer() {
        KeyguardManager keyguard = getSystemService(KeyguardManager.class);
        if (!keyguard.isKeyguardLocked()) {
            open();
            return;
        }
        keyguard.requestDismissKeyguard(this, new KeyguardManager.KeyguardDismissCallback() {
            @Override
            public void onDismissSucceeded() {
                open();
            }
        });
    }

    private void open() {
        String id = call;
        startActivity(Ringing.app(this, id, getIntent().getStringExtra(Ringing.CONVERSATION)));
        Ringing.over(this, id);
    }

    private LinearLayout column() {
        LinearLayout column = new LinearLayout(this);
        column.setOrientation(LinearLayout.VERTICAL);
        column.setGravity(Gravity.CENTER_HORIZONTAL);
        return column;
    }

    private static LinearLayout.LayoutParams half() {
        return new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1);
    }

    private TextView text(String words, int size) {
        TextView view = new TextView(this);
        view.setText(words);
        view.setTextSize(size);
        view.setTextColor(Color.WHITE);
        view.setGravity(Gravity.CENTER);
        view.setMaxLines(3);
        return view;
    }

    private View button(String label, String sign, int color, Runnable pressed) {
        LinearLayout whole = column();
        TextView disc = text(sign, 30);
        GradientDrawable round = new GradientDrawable();
        round.setShape(GradientDrawable.OVAL);
        round.setColor(color);
        disc.setBackground(new RippleDrawable(ColorStateList.valueOf(0x55FFFFFF), round, null));
        disc.setContentDescription(label);
        disc.setOnClickListener(view -> pressed.run());
        whole.addView(disc, new LinearLayout.LayoutParams(dp(76), dp(76)));
        TextView name = text(label, 15);
        name.setPadding(0, dp(10), 0, 0);
        name.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        whole.addView(name);
        return whole;
    }

    private int dp(int points) {
        return Math.round(points * getResources().getDisplayMetrics().density);
    }
}
