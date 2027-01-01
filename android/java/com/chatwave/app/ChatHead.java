package com.chatwave.app;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Person;
import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.content.LocusId;
import android.content.SharedPreferences;
import android.content.pm.ShortcutInfo;
import android.content.pm.ShortcutManager;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.Icon;
import android.net.Uri;
import android.os.Build;
import android.os.Looper;
import android.os.SystemClock;
import android.provider.Settings;
import android.util.Log;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;

/**
 * Bubbles: a conversation that floats over other apps (Android 11 and later). The system shows a message's
 * notification as one if the user lets it, and only if it is about a conversation the system knows: a shortcut.
 */
public final class ChatHead {
    /** What {@link #setting} answers. */
    private static final int NONE = -1;
    private static final int OFF = 0;
    private static final int ALL = 1;
    private static final int CHOSEN = 2;
    private static final int UNKNOWN = 3;

    /** By conversation: the address of its picture, as the app last knew it. */
    private static final String FACES = "faces";
    private static final int MOST_BYTES = 2 * 1024 * 1024;
    private static final int TIMEOUT_MS = 4_000;
    /** How long the system may take to make a bubble of a notification. */
    private static final int PATIENCE_MS = 2_000;
    /** An adaptive icon, of which the system shows the two thirds in the middle. */
    private static final int ICON = 324;
    private static final int SEEN = 216;

    /** Behind the initial of a name, and the initial: the light {@code TONES} of {@code src/ui.rs}. */
    private static final int[][] TONES = {
        {0xffffd9d1, 0xff7d2219}, {0xffffdfbd, 0xff6e3a00}, {0xffe4dbff, 0xff472a96}, {0xffcdeed3, 0xff175c2c},
        {0xffc2ecee, 0xff00535c}, {0xffd3e5ff, 0xff174a8c}, {0xffffd8e6, 0xff8a1f4e},
    };

    private static volatile boolean opened;
    /** The conversation of the bubble that is open in front of the user. */
    private static volatile String shown;
    /** Whether the app itself can be seen, so that it rings by itself. */
    private static volatile boolean appSeen;

    private ChatHead() {}

    // --- The bubble that is open ---------------------------------------------------

    static void opened() {
        opened = true;
    }

    /** Whether this process ever had a bubble: only then may an app that starts be in one. */
    public static boolean any() {
        return opened;
    }

    /** The conversation this activity is the bubble of; null for the app itself. */
    public static String of(Activity activity) {
        return activity instanceof ChatHeadActivity ? ((ChatHeadActivity) activity).conversation() : null;
    }

    static void shows(String conversation) {
        shown = conversation;
    }

    static void hides(String conversation) {
        if (conversation != null && conversation.equals(shown)) shown = null;
    }

    static String shown() {
        return shown;
    }

    public static void appSeen(boolean seen) {
        appSeen = seen;
    }

    static boolean appSeen() {
        return appSeen;
    }

    /** Opens the app itself at this conversation. */
    public static void openApp(Activity from, String conversation) {
        from.startActivity(app(from, conversation));
    }

    static Intent app(Context context, String conversation) {
        return context.getPackageManager().getLaunchIntentForPackage(context.getPackageName())
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .putExtra(Messages.CONVERSATION, conversation);
    }

    /** The conversation is no more: its bubble goes. */
    public static void end(Activity activity) {
        if (activity instanceof ChatHeadActivity) activity.finishAndRemoveTask();
    }

    // --- The user's choice, which the system keeps ----------------------------------

    /** Which conversations may be bubbles; {@link #NONE}: the phone has no bubbles. */
    public static int setting(Context context) {
        if (Build.VERSION.SDK_INT < 30 || context.getSystemService(ActivityManager.class).isLowRamDevice()) return NONE;
        NotificationManager manager = manager(context);
        if (Build.VERSION.SDK_INT < 31) return manager.areBubblesAllowed() ? ALL : UNKNOWN;
        if (!manager.areBubblesEnabled()) return OFF;
        switch (manager.getBubblePreference()) {
            case NotificationManager.BUBBLE_PREFERENCE_ALL: return ALL;
            case NotificationManager.BUBBLE_PREFERENCE_SELECTED: return CHOSEN;
            default: return OFF;
        }
    }

    /** Opens the system's page of that choice. */
    public static void settings(Activity from) {
        String app = from.getPackageName();
        if (!manager(from).areNotificationsEnabled()) {
            // Without them there are no bubbles either.
            from.startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, app));
            return;
        }
        try {
            from.startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_BUBBLE_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, app));
        } catch (ActivityNotFoundException e) {
            from.startActivity(new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                    .putExtra(Settings.EXTRA_APP_PACKAGE, app));
        }
    }

    // --- Notifications ---------------------------------------------------------------

    /**
     * The user asks for the bubble of a conversation, from the app: it comes opened. Whether the system lets it.
     * Waits: not for the main thread.
     */
    public static boolean open(Context context, String conversation, String title, String body) {
        int setting = setting(context);
        NotificationManager manager = manager(context);
        if (setting == NONE || setting == OFF || !manager.areNotificationsEnabled()) return false;
        String sounds = Sounds.channel(context, Sounds.MESSAGES, conversation);
        if (setting != ALL) {
            NotificationChannel channel = manager.getNotificationChannel(sounds, conversation);
            if (channel == null || !channel.canBubble()) return false;
        }
        // The user may have turned off the bubbles of this one, which only the system knows.
        Notification before = Messages.shown(context, conversation);
        Notification.Builder builder = new Notification.Builder(context, sounds)
                .setSmallIcon(context.getResources().getIdentifier("ic_notification", "drawable", context.getPackageName()))
                .setContentTitle(title)
                .setContentText(body)
                .setCategory(Notification.CATEGORY_MESSAGE)
                .setAutoCancel(true)
                // No sound: nothing came. The first time by its group, as "once" counts from there.
                .setOnlyAlertOnce(true)
                .setGroup("opened")
                .setGroupAlertBehavior(Notification.GROUP_ALERT_SUMMARY)
                .setContentIntent(PendingIntent.getActivity(context, conversation.hashCode(), app(context, conversation),
                        PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE));
        dress(context, builder, conversation, title, body, true);
        manager.notify(conversation, 0, builder.build());
        long end = SystemClock.elapsedRealtime() + PATIENCE_MS;
        do {
            SystemClock.sleep(100);
            Notification now = Messages.shown(context, conversation);
            if (now != null && isBubble(now) && "opened".equals(now.getGroup())) {
                // Android 13 and older show no bubble of one that its group keeps silent.
                manager.notify(conversation, 0, builder.setGroupAlertBehavior(Notification.GROUP_ALERT_ALL).build());
                return true;
            }
        } while (SystemClock.elapsedRealtime() < end);
        if (before == null) {
            manager.cancel(conversation, 0);
        } else {
            before.flags |= Notification.FLAG_ONLY_ALERT_ONCE;
            manager.notify(conversation, 0, before);
        }
        return false;
    }

    /**
     * Makes the notification of a message one of a conversation, which can be a bubble. {@code open}: the user asked
     * for the bubble, not for a notification.
     */
    static void dress(
            Context context, Notification.Builder builder, String conversation, String title, String body, boolean open) {
        if (Build.VERSION.SDK_INT < 30 || title == null || title.isEmpty()) return;
        try {
            Icon face = Icon.createWithAdaptiveBitmap(face(context, conversation, title));
            Person person = new Person.Builder().setKey(conversation).setName(title).setIcon(face).build();
            LocusId locus = new LocusId(conversation);
            context.getSystemService(ShortcutManager.class).pushDynamicShortcut(new ShortcutInfo.Builder(context, conversation)
                    .setShortLabel(title)
                    .setLongLived(true)
                    .setPerson(person)
                    .setIcon(face)
                    .setLocusId(locus)
                    .setIntent(app(context, conversation))
                    .build());
            // Another address for each conversation, or they would share one bubble's activity.
            Intent head = new Intent(context, ChatHeadActivity.class)
                    .setAction(Intent.ACTION_VIEW)
                    .setData(new Uri.Builder().scheme("wave-head").opaquePart(conversation).build())
                    .putExtra(Messages.CONVERSATION, conversation);
            // The system adds to it how the bubble is shown.
            int flags = PendingIntent.FLAG_UPDATE_CURRENT | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            builder.setShortcutId(conversation)
                    .setLocusId(locus)
                    .setStyle(new Notification.MessagingStyle(new Person.Builder().setName(Language.say(context, "Bạn", "You")).build())
                            .addMessage(body == null ? "" : body, System.currentTimeMillis(), person))
                    .setBubbleMetadata(new Notification.BubbleMetadata.Builder(
                                    PendingIntent.getActivity(context, conversation.hashCode(), head, flags), face)
                            .setDesiredHeight(640)
                            .setAutoExpandBubble(open)
                            .setSuppressNotification(open)
                            .build());
        } catch (RuntimeException e) {
            // It still shows, as a plain one.
            Log.w("Wave", "no bubble", e);
        }
    }

    static boolean isBubble(Notification notification) {
        return Build.VERSION.SDK_INT >= 30 && (notification.flags & Notification.FLAG_BUBBLE) != 0
                && notification.getBubbleMetadata() != null;
    }

    /** The same notification out of the shade: canceling it would take its bubble away too. */
    static Notification onlyBubble(Context context, Notification notification) {
        Notification.BubbleMetadata bubble = notification.getBubbleMetadata();
        return Notification.Builder.recoverBuilder(context, notification)
                .setOnlyAlertOnce(true)
                .setBubbleMetadata(new Notification.BubbleMetadata.Builder(bubble.getIntent(), bubble.getIcon())
                        .setDesiredHeight(bubble.getDesiredHeight())
                        .setSuppressNotification(true)
                        .build())
                .build();
    }

    /** The user signed out, or notifications are to name nobody: the system forgets the conversations. */
    public static void forget(Context context) {
        context.getSharedPreferences(FACES, Context.MODE_PRIVATE).edit().clear().apply();
        File[] pictures = folder(context).listFiles();
        if (pictures != null) {
            for (File picture : pictures) picture.delete();
        }
        if (Build.VERSION.SDK_INT < 30) return;
        ShortcutManager manager = context.getSystemService(ShortcutManager.class);
        List<String> known = new ArrayList<>();
        for (ShortcutInfo shortcut : manager.getShortcuts(ShortcutManager.FLAG_MATCH_DYNAMIC | ShortcutManager.FLAG_MATCH_CACHED)) {
            known.add(shortcut.getId());
        }
        manager.removeAllDynamicShortcuts();
        if (!known.isEmpty()) manager.removeLongLivedShortcuts(known);
    }

    /** The user hid this conversation: its notification goes, with it the bubble, and the system forgets it. */
    public static void hide(Context context, String conversation) {
        manager(context).cancel(conversation, 0);
        if (Build.VERSION.SDK_INT < 30) return;
        List<String> known = List.of(conversation);
        ShortcutManager manager = context.getSystemService(ShortcutManager.class);
        manager.removeDynamicShortcuts(known);
        manager.removeLongLivedShortcuts(known);
    }

    // --- Pictures --------------------------------------------------------------------

    /** The addresses of the conversations' pictures, for those that have one. */
    public static void faces(Context context, String[] conversations, String[] addresses) {
        SharedPreferences.Editor edit = context.getSharedPreferences(FACES, Context.MODE_PRIVATE).edit().clear();
        for (int i = 0; i < conversations.length; i++) edit.putString(conversations[i], addresses[i]);
        edit.apply();
    }

    private static Bitmap face(Context context, String conversation, String title) {
        int sum = 7;
        for (int c : title.codePoints().toArray()) sum = sum * 31 + c;
        int[] tone = TONES[Integer.remainderUnsigned(sum, TONES.length)];
        Bitmap face = Bitmap.createBitmap(ICON, ICON, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(face);
        canvas.drawColor(tone[0]);
        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG | Paint.FILTER_BITMAP_FLAG);
        Bitmap picture = picture(context, conversation);
        if (picture != null) {
            int edge = (ICON - SEEN) / 2;
            int side = Math.min(picture.getWidth(), picture.getHeight());
            int left = (picture.getWidth() - side) / 2;
            int top = (picture.getHeight() - side) / 2;
            canvas.drawBitmap(picture, new Rect(left, top, left + side, top + side),
                    new Rect(edge, edge, edge + SEEN, edge + SEEN), paint);
            return face;
        }
        String initial = title.substring(0, title.offsetByCodePoints(0, 1)).toUpperCase();
        paint.setColor(tone[1]);
        paint.setTextSize(SEEN * 0.45f);
        paint.setTypeface(Typeface.DEFAULT_BOLD);
        paint.setTextAlign(Paint.Align.CENTER);
        canvas.drawText(initial, ICON / 2f, ICON / 2f - (paint.ascent() + paint.descent()) / 2, paint);
        return face;
    }

    private static Bitmap picture(Context context, String conversation) {
        String address = context.getSharedPreferences(FACES, Context.MODE_PRIVATE).getString(conversation, null);
        if (address == null) return null;
        // A new picture has a new address.
        File kept = new File(folder(context), UUID.nameUUIDFromBytes(address.getBytes(StandardCharsets.UTF_8)).toString());
        try {
            byte[] bytes;
            if (kept.exists()) {
                bytes = Files.readAllBytes(kept.toPath());
            } else if (Looper.myLooper() == Looper.getMainLooper()) {
                return null;
            } else {
                bytes = fetch(address);
                kept.getParentFile().mkdirs();
                try (FileOutputStream out = new FileOutputStream(kept)) {
                    out.write(bytes);
                }
            }
            BitmapFactory.Options options = new BitmapFactory.Options();
            options.inJustDecodeBounds = true;
            BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
            options.inJustDecodeBounds = false;
            options.inSampleSize = Math.max(1, Math.min(options.outWidth, options.outHeight) / SEEN);
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.length, options);
        } catch (IOException e) {
            Log.w("Wave", "no picture for the bubble", e);
            return null;
        }
    }

    private static byte[] fetch(String address) throws IOException {
        HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
        connection.setConnectTimeout(TIMEOUT_MS);
        connection.setReadTimeout(TIMEOUT_MS);
        try (InputStream in = connection.getInputStream()) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] part = new byte[16 * 1024];
            for (int read; (read = in.read(part)) > 0; ) {
                out.write(part, 0, read);
                if (out.size() > MOST_BYTES) throw new IOException("too large");
            }
            return out.toByteArray();
        } finally {
            connection.disconnect();
        }
    }

    private static File folder(Context context) {
        return new File(context.getCacheDir(), FACES);
    }

    private static NotificationManager manager(Context context) {
        return context.getSystemService(NotificationManager.class);
    }
}
