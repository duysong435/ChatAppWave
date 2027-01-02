package com.chatwave.app;

import android.content.Context;
import android.content.SharedPreferences;
import android.os.LocaleList;

/**
 * The language of what Android shows while the app may not run, as the app chose it ({@code src/language.rs}). Until
 * it has run once, as the phone has it.
 */
public final class Language {
    private static final String KEPT = "language";
    private static final String CODE = "code";

    private Language() {}

    /** The app shows in this one now: what the system names, or keeps on the home screen, follows. */
    public static synchronized void set(Context context, String code) {
        SharedPreferences kept = context.getSharedPreferences(KEPT, Context.MODE_PRIVATE);
        if (code.equals(kept.getString(CODE, null))) return;
        kept.edit().putString(CODE, code).commit();
        Sounds.rename(context);
        Requests.channel(context);
        Snaps.channel(context);
        SnapWidget.again(context);
    }

    /**
     * The first language of the phone. The default list keeps the user's order; in the one of the app's resources,
     * Android puts a language that the app has texts in first: Vietnamese on a phone in French and Vietnamese.
     */
    public static String phone() {
        return LocaleList.getDefault().get(0).getLanguage();
    }

    static String say(Context context, String vietnamese, String english) {
        String code = context.getSharedPreferences(KEPT, Context.MODE_PRIVATE).getString(CODE, phone());
        return code.equals("vi") ? vietnamese : english;
    }
}
