package com.chatwave.app;

import android.content.Context;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.os.Build;
import android.os.PowerManager;

/**
 * Where a call is heard. The web view that carries it plays through the
 * loudspeaker unless told otherwise. All of it on the main thread.
 */
public final class CallAudio {
    /** Turns the screen off at the ear, where a cheek would press buttons. */
    private static PowerManager.WakeLock near;

    private CallAudio() {}

    /**
     * Through the loudspeaker, or else a headset or the earpiece. `start`: the
     * user did not choose yet, and a headset goes first. Whether it is the
     * loudspeaker now.
     */
    public static boolean route(Context context, boolean speaker, boolean start) {
        AudioManager audio = context.getSystemService(AudioManager.class);
        // The web view does this only on a phone with an echo canceller of its
        // own. On others it plays the call as media, which follows the choice
        // below only in this mode.
        audio.setMode(AudioManager.MODE_IN_COMMUNICATION);
        boolean ear;
        if (Build.VERSION.SDK_INT >= 31) {
            AudioDeviceInfo loud = null;
            AudioDeviceInfo small = null;
            AudioDeviceInfo headset = null;
            for (AudioDeviceInfo device : audio.getAvailableCommunicationDevices()) {
                switch (device.getType()) {
                    case AudioDeviceInfo.TYPE_BUILTIN_SPEAKER:
                        loud = device;
                        break;
                    case AudioDeviceInfo.TYPE_BUILTIN_EARPIECE:
                        small = device;
                        break;
                    default:
                        headset = device;
                }
            }
            AudioDeviceInfo quiet = headset != null ? headset : small;
            // A tablet may have nothing but the loudspeaker.
            if (quiet == null || (start && headset != null)) {
                speaker = quiet == null;
            }
            AudioDeviceInfo chosen = speaker ? loud : quiet;
            if (chosen != null) {
                audio.setCommunicationDevice(chosen);
            }
            ear = chosen != null && chosen == small;
        } else {
            boolean headset = audio.isWiredHeadsetOn() || audio.isBluetoothScoOn();
            if (start && headset) {
                speaker = false;
            }
            audio.setSpeakerphoneOn(speaker);
            ear = !speaker && !headset;
        }
        atEar(context, ear);
        return speaker;
    }

    /** The call is over: other apps sound as before. */
    public static void end(Context context) {
        AudioManager audio = context.getSystemService(AudioManager.class);
        if (Build.VERSION.SDK_INT >= 31) {
            audio.clearCommunicationDevice();
        } else {
            audio.setSpeakerphoneOn(false);
        }
        audio.setMode(AudioManager.MODE_NORMAL);
        atEar(context, false);
    }

    private static void atEar(Context context, boolean on) {
        PowerManager power = context.getSystemService(PowerManager.class);
        if (near == null && on && power.isWakeLockLevelSupported(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK)) {
            near = power.newWakeLock(PowerManager.PROXIMITY_SCREEN_OFF_WAKE_LOCK, "wave:call");
            near.setReferenceCounted(false);
        }
        if (near == null) {
            return;
        }
        if (on) {
            // No call lasts longer without somebody pressing something.
            near.acquire(4 * 60 * 60 * 1000L);
        } else if (near.isHeld()) {
            near.release();
        }
    }
}
