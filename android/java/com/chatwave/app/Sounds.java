package com.chatwave.app;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.media.MediaPlayer;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.util.Log;
import java.io.IOException;

/**
 * What messages and calls sound like, as the user chose on this device ({@code src/sounds.rs}). Android lets nobody
 * change the sound of a notification channel, so each choice has a channel of its own, and only that one exists.
 * Wave's own sounds are {@code res/raw}, named as the channel ({@code android/make-sounds.mjs}).
 */
public final class Sounds {
    static final String MESSAGES = "messages";
    static final String CALLS = "ringing";

    /** Wave's own, until the user chooses. */
    private static final String FIRST = "wave";
    /** What the phone plays for other apps. */
    private static final String SYSTEM = "system";
    private static final String SILENT = "silent";

    private static final String KEPT = "sounds";
    private static final long[] SHAKES = {0, 800, 600, 800, 1800};

    /** What {@link #play} began. */
    private static MediaPlayer player;
    private static Vibrator shaking;

    private Sounds() {}

    /** Makes the channels that are not there, so that the system's settings show them. */
    public static void channels(Context context) {
        channel(context, MESSAGES);
        channel(context, CALLS);
        Requests.channel(context);
    }

    /** The user chose: from now on, notifications sound like this. */
    public static synchronized void choose(Context context, String kind, String name) {
        context.getSharedPreferences(KEPT, Context.MODE_PRIVATE).edit().putString(kind, name).apply();
        channel(context, kind);
    }

    /** The channel for messages or calls; made, in place of the one before, if it is not there. */
    static synchronized String channel(Context context, String kind) {
        String name = context.getSharedPreferences(KEPT, Context.MODE_PRIVATE).getString(kind, FIRST);
        String id = kind + "_" + name;
        NotificationManager manager = context.getSystemService(NotificationManager.class);
        if (manager.getNotificationChannel(id) != null) return id;

        NotificationChannel before = null;
        for (NotificationChannel other : manager.getNotificationChannels()) {
            // The plain name is that of a version that had one sound.
            if (other.getId().equals(kind) || other.getId().startsWith(kind + "_")) before = other;
        }
        boolean calls = kind.equals(CALLS);
        // Who turned the notifications down or off in the system's settings meant all of them.
        NotificationChannel channel = new NotificationChannel(id, calls ? "Cuộc gọi đến" : "Tin nhắn",
                before == null ? NotificationManager.IMPORTANCE_HIGH : before.getImportance());
        channel.setSound(sound(context, kind, name), attributes(kind));
        channel.enableVibration(before == null ? calls : before.shouldVibrate());
        if (calls) {
            channel.setVibrationPattern(SHAKES);
            channel.setLockscreenVisibility(Notification.VISIBILITY_PUBLIC);
        }
        manager.createNotificationChannel(channel);
        for (NotificationChannel other : manager.getNotificationChannels()) {
            boolean old = other.getId().equals(kind) || other.getId().startsWith(kind + "_");
            if (old && !other.getId().equals(id)) manager.deleteNotificationChannel(other.getId());
        }
        return id;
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
            // The phone's own may be a file that is no longer there.
            return name.equals(SYSTEM) && play(context, kind, FIRST, rings);
        }
        player = made;
        return audio.getStreamVolume(kind.equals(CALLS) ? AudioManager.STREAM_RING : AudioManager.STREAM_NOTIFICATION) > 0;
    }

    public static synchronized void stop() {
        if (player != null) player.release();
        player = null;
        if (shaking != null) shaking.cancel();
        shaking = null;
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
                // By name: the numbers of resources change from version to version.
                return Uri.parse("android.resource://" + context.getPackageName() + "/raw/" + kind + "_" + name);
        }
    }

    private static AudioAttributes attributes(String kind) {
        return new AudioAttributes.Builder()
                .setUsage(kind.equals(CALLS) ? AudioAttributes.USAGE_NOTIFICATION_RINGTONE : AudioAttributes.USAGE_NOTIFICATION)
                .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                .build();
    }
}
