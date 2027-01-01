package com.chatwave.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.media.MediaMetadataRetriever;
import android.media.MediaPlayer;
import android.media.Ringtone;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.util.Log;
import java.io.IOException;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

/**
 * What messages and calls sound like, as the user chose on this device ({@code src/sounds.rs}): for all
 * conversations, and for some of them apart. Android lets nobody change the sound of a notification channel, so each
 * choice has a channel of its own, and only those in use exist. Wave's own sounds are {@code res/raw}, named as the
 * channel ({@code android/make-sounds.mjs}); others, of the phone or of the user's files, have an address.
 */
public final class Sounds {
    static final String MESSAGES = "messages";
    static final String CALLS = "ringing";

    /** Wave's own, until the user chooses. */
    private static final String FIRST = "wave";
    /** What the phone plays for other apps. */
    private static final String SYSTEM = "system";
    private static final String SILENT = "silent";

    /**
     * Under the kind: the name of the choice for all conversations; under the kind, "/" and a conversation: that one's.
     * Under {@link #ADDRESS} and {@link #LABEL} and a name: where the sound is, and what the user calls it.
     */
    private static final String KEPT = "sounds";
    private static final String ADDRESS = "address/";
    private static final String LABEL = "label/";

    /** Who plays the sounds of notifications: it may not read the app's files unless it is let. */
    private static final String PLAYER = "com.android.systemui";
    private static final long[] SHAKES = {0, 800, 600, 800, 1800};

    /**
     * Android 15 and later silence an app's next notification for five seconds after one that made a sound, if there
     * was another shortly before; calls too, but not alarms.
     */
    private static final long SILENCED_MS = 5_500;
    /** When a notification last made a sound, as {@link SystemClock#elapsedRealtime} has it. */
    private static long heard = -SILENCED_MS;

    /** What {@link #play} began: one of the first two. */
    private static MediaPlayer player;
    private static Ringtone ringtone;
    private static Vibrator shaking;

    private Sounds() {}

    /** Makes the channels that are not there, so that the system's settings show them. */
    public static synchronized void channels(Context context) {
        tidy(context, MESSAGES);
        tidy(context, CALLS);
        Requests.channel(context);
        Snaps.channel(context);
    }

    /**
     * The user chose: from now on, notifications sound like this. Without a conversation: those of all that have no
     * choice of their own. Without a name: that conversation has none any more. Whether Android lets the app use it.
     */
    public static synchronized boolean choose(
            Context context, String kind, String conversation, String name, String label, String address) {
        SharedPreferences kept = kept(context);
        String slot = conversation == null ? kind : kind + "/" + conversation;
        SharedPreferences.Editor edit = kept.edit();
        if (name == null) {
            edit.remove(slot);
        } else {
            try {
                Uri sound = address == null ? sound(context, kind, name) : Uri.parse(address);
                make(context, kind, name, title(context, kind, label), sound);
            } catch (RuntimeException e) {
                Log.w("Wave", "not for a channel: " + address, e);
                return false;
            }
            edit.putString(slot, name).putString(LABEL + name, label);
            if (address != null) edit.putString(ADDRESS + name, address);
        }
        edit.apply();
        tidy(context, kind);
        return true;
    }

    /** These conversations have no choice of their own any more; without them: none has. */
    public static synchronized void forget(Context context, String[] conversations) {
        SharedPreferences kept = kept(context);
        SharedPreferences.Editor edit = kept.edit();
        for (String kind : new String[] {MESSAGES, CALLS}) {
            if (conversations != null) {
                for (String conversation : conversations) edit.remove(kind + "/" + conversation);
                continue;
            }
            for (String slot : kept.getAll().keySet()) {
                if (slot.startsWith(kind + "/")) edit.remove(slot);
            }
        }
        edit.apply();
        tidy(context, MESSAGES);
        tidy(context, CALLS);
    }

    /** In another language. Those that are not there yet come with the first notification. */
    static synchronized void rename(Context context) {
        for (String kind : new String[] {MESSAGES, CALLS}) {
            for (NotificationChannel channel : manager(context).getNotificationChannels()) {
                if (!channel.getId().startsWith(kind + "_")) continue;
                tidy(context, kind);
                break;
            }
        }
    }

    /** The channel for messages or calls of a conversation; made if it is not there. */
    static synchronized String channel(Context context, String kind, String conversation) {
        SharedPreferences kept = kept(context);
        String all = kept.getString(kind, FIRST);
        String name = kept.getString(kind + "/" + conversation, all);
        String id = kind + "_" + name;
        if (manager(context).getNotificationChannel(id) == null) tidy(context, kind);
        // What the player was let read is forgotten when the phone restarts.
        share(context, sound(context, kind, name));
        return id;
    }

    /** A notification that makes a sound was shown. */
    static synchronized void heard() {
        heard = SystemClock.elapsedRealtime();
    }

    /** For how long yet Android may keep the next notification silent, in milliseconds. */
    static synchronized long silenced() {
        return Build.VERSION.SDK_INT < 35 ? 0 : Math.max(0, heard + SILENCED_MS - SystemClock.elapsedRealtime());
    }

    /** Makes the channels in use, and takes away the others and what is known of them. */
    private static void tidy(Context context, String kind) {
        SharedPreferences kept = kept(context);
        String all = kept.getString(kind, FIRST);
        Map<String, String> used = new HashMap<>();
        Set<String> everywhere = new HashSet<>();
        for (Map.Entry<String, ?> entry : kept.getAll().entrySet()) {
            String slot = entry.getKey();
            if (slot.startsWith(ADDRESS) || slot.startsWith(LABEL)) continue;
            String name = String.valueOf(entry.getValue());
            everywhere.add(name);
            if (slot.startsWith(kind + "/")) used.put(name, title(context, kind, kept.getString(LABEL + name, null)));
        }
        used.put(all, title(context, kind, null));
        for (Map.Entry<String, String> one : used.entrySet()) {
            String name = one.getKey();
            try {
                make(context, kind, name, one.getValue(), sound(context, kind, name));
            } catch (RuntimeException e) {
                // It could be used once: what the phone had there is gone.
                Log.w("Wave", "no channel for " + name, e);
                make(context, kind, name, one.getValue(), sound(context, kind, FIRST));
            }
        }
        NotificationManager manager = manager(context);
        for (NotificationChannel other : manager.getNotificationChannels()) {
            // The system's own, with what the user set for one conversation, such as its bubble.
            String parent = parent(other);
            if (parent != null && parent.startsWith(kind + "_") && used.containsKey(parent.substring(kind.length() + 1))) continue;
            // The plain name is that of a version that had one sound.
            boolean old = other.getId().equals(kind)
                    || other.getId().startsWith(kind + "_") && !used.containsKey(other.getId().substring(kind.length() + 1));
            if (old) manager.deleteNotificationChannel(other.getId());
        }
        SharedPreferences.Editor edit = kept.edit();
        for (String slot : kept.getAll().keySet()) {
            for (String of : new String[] {ADDRESS, LABEL}) {
                if (slot.startsWith(of) && !everywhere.contains(slot.substring(of.length()))) edit.remove(slot);
            }
        }
        edit.apply();
    }

    /** Makes a channel; one that is there gets this title, and stays as the user set it. */
    private static void make(Context context, String kind, String name, String title, Uri sound) {
        NotificationManager manager = manager(context);
        String id = kind + "_" + name;
        NotificationChannel there = manager.getNotificationChannel(id);
        if (there != null) {
            if (title.contentEquals(there.getName())) return;
            there.setName(title);
            manager.createNotificationChannel(there);
            return;
        }
        // Who turned the notifications down or off in the system's settings meant all of them.
        NotificationChannel before = null;
        String all = kind + "_" + kept(context).getString(kind, FIRST);
        for (NotificationChannel other : manager.getNotificationChannels()) {
            if (parent(other) != null) continue;
            boolean same = other.getId().equals(kind) || other.getId().startsWith(kind + "_");
            if (same && (before == null || other.getId().equals(all))) before = other;
        }
        boolean calls = kind.equals(CALLS);
        NotificationChannel channel = new NotificationChannel(id, title,
                before == null ? NotificationManager.IMPORTANCE_HIGH : before.getImportance());
        channel.setSound(sound, attributes(kind));
        channel.enableVibration(before == null ? calls : before.shouldVibrate());
        if (calls) {
            channel.setVibrationPattern(SHAKES);
            channel.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
        }
        share(context, sound);
        manager.createNotificationChannel(channel);
    }

    /** The channel this one was made from for a single conversation; null for others. */
    private static String parent(NotificationChannel channel) {
        return Build.VERSION.SDK_INT >= 30 && channel.getConversationId() != null ? channel.getParentChannelId() : null;
    }

    /** What the system's settings call a channel; without a label: the one of all conversations. */
    private static String title(Context context, String kind, String label) {
        String title = kind.equals(CALLS)
                ? Language.say(context, "Cuộc gọi đến", "Incoming calls")
                : Language.say(context, "Tin nhắn", "Messages");
        return label == null ? title : title + " · " + label;
    }

    /**
     * Plays a choice, instead of what plays: once to try it, or until {@link #stop} for a call that comes while the
     * app is in front. As loud as a notification is, and so not at all on a phone that is silenced: whether it can be
     * heard.
     */
    public static synchronized boolean play(Context context, String kind, String name, boolean rings) {
        stop();
        AudioManager audio = context.getSystemService(AudioManager.class);
        if (rings && audio.getRingerMode() != AudioManager.RINGER_MODE_SILENT) {
            shaking = context.getSystemService(Vibrator.class);
            shaking.vibrate(VibrationEffect.createWaveform(SHAKES, 0), attributes(kind));
        }
        Uri sound = sound(context, kind, name);
        if (sound == null) return true;
        if (!begin(context, kind, sound, rings) && !beginRingtone(context, kind, sound, rings)) {
            // It may be a file that is no longer there.
            return !name.equals(FIRST) && play(context, kind, FIRST, rings);
        }
        return audio.getStreamVolume(kind.equals(CALLS) ? AudioManager.STREAM_RING : AudioManager.STREAM_NOTIFICATION) > 0;
    }

    private static boolean begin(Context context, String kind, Uri sound, boolean rings) {
        MediaPlayer made = new MediaPlayer();
        try {
            made.setAudioAttributes(attributes(kind));
            made.setDataSource(context, sound);
            made.setLooping(rings);
            made.prepare();
            made.start();
        } catch (IOException | RuntimeException e) {
            Log.w("Wave", "no sound: " + sound, e);
            made.release();
            return false;
        }
        player = made;
        return true;
    }

    /** A ringtone the user added to the phone is a file only the system reads: it plays it for the app. */
    private static boolean beginRingtone(Context context, String kind, Uri sound, boolean rings) {
        Ringtone made = RingtoneManager.getRingtone(context, sound);
        if (made == null) return false;
        made.setAudioAttributes(attributes(kind));
        if (Build.VERSION.SDK_INT >= 28) made.setLooping(rings);
        made.play();
        ringtone = made;
        return true;
    }

    public static synchronized void stop() {
        if (player != null) player.release();
        player = null;
        if (ringtone != null) ringtone.stop();
        ringtone = null;
        if (shaking != null) shaking.cancel();
        shaking = null;
    }

    /** The system's page of ringtones; {@code address}: the one chosen now. */
    public static Intent picker(Context context, String kind, String address) {
        boolean calls = kind.equals(CALLS);
        return new Intent(RingtoneManager.ACTION_RINGTONE_PICKER)
                .putExtra(RingtoneManager.EXTRA_RINGTONE_TYPE, calls ? RingtoneManager.TYPE_RINGTONE : RingtoneManager.TYPE_NOTIFICATION)
                .putExtra(RingtoneManager.EXTRA_RINGTONE_TITLE, calls
                        ? Language.say(context, "Chuông cuộc gọi", "Ringtone for calls")
                        : Language.say(context, "Âm báo tin nhắn", "Sound for messages"))
                .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_DEFAULT, false)
                .putExtra(RingtoneManager.EXTRA_RINGTONE_SHOW_SILENT, false)
                .putExtra(RingtoneManager.EXTRA_RINGTONE_EXISTING_URI, address == null ? null : Uri.parse(address));
    }

    /** What was chosen on that page: its address and its name, or nothing. */
    public static String[] picked(Context context, Intent answer) {
        Uri sound = answer == null ? null : answer.getParcelableExtra(RingtoneManager.EXTRA_RINGTONE_PICKED_URI);
        if (sound == null) return null;
        Ringtone ringtone = RingtoneManager.getRingtone(context, sound);
        String title = ringtone == null ? null : ringtone.getTitle(context);
        return new String[] {sound.toString(), title == null ? Language.say(context, "Nhạc chuông của máy", "Phone's ringtone") : title};
    }

    /** How long a file plays, in milliseconds; 0 if it does not. */
    public static long length(String path) {
        MediaMetadataRetriever reader = new MediaMetadataRetriever();
        try {
            reader.setDataSource(path);
            if (reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_HAS_AUDIO) == null) return 0;
            return Long.parseLong(reader.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION));
        } catch (RuntimeException e) {
            return 0;
        } finally {
            try {
                reader.release();
            } catch (IOException e) {
                Log.w("Wave", "a file stays open", e);
            }
        }
    }

    /** Wave's sound for what the user cannot choose. */
    static void own(NotificationChannel channel, Context context) {
        channel.setSound(sound(context, MESSAGES, FIRST), attributes(MESSAGES));
    }

    private static Uri sound(Context context, String kind, String name) {
        switch (name) {
            case SILENT:
                return null;
            case SYSTEM:
                return RingtoneManager.getDefaultUri(
                        kind.equals(CALLS) ? RingtoneManager.TYPE_RINGTONE : RingtoneManager.TYPE_NOTIFICATION);
            default:
                String address = kept(context).getString(ADDRESS + name, null);
                if (address != null) return Uri.parse(address);
                // By name: the numbers of resources change from version to version.
                return Uri.parse("android.resource://" + context.getPackageName() + "/raw/" + kind + "_" + name);
        }
    }

    /** Lets the system play one of the app's files. */
    private static void share(Context context, Uri sound) {
        if (sound == null || !(context.getPackageName() + ".files").equals(sound.getAuthority())) return;
        try {
            context.grantUriPermission(PLAYER, sound, Intent.FLAG_GRANT_READ_URI_PERMISSION);
        } catch (RuntimeException e) {
            Log.w("Wave", "the system may not play " + sound, e);
        }
    }

    private static AudioAttributes attributes(String kind) {
        return new AudioAttributes.Builder()
                .setUsage(kind.equals(CALLS) ? AudioAttributes.USAGE_NOTIFICATION_RINGTONE : AudioAttributes.USAGE_NOTIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build();
    }

    private static SharedPreferences kept(Context context) {
        return context.getSharedPreferences(KEPT, Context.MODE_PRIVATE);
    }

    private static NotificationManager manager(Context context) {
        return context.getSystemService(NotificationManager.class);
    }
}
