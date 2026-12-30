package com.chatwave.app;

import android.content.Context;
import android.location.Location;
import android.location.LocationListener;
import android.location.LocationManager;
import android.os.Bundle;
import android.os.HandlerThread;
import android.os.SystemClock;
import android.util.Log;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

/** Roughly where the device is, from the system itself: not every phone has Google's services. */
public final class Place {
    private static final String TAG = "Wave";
    /** Best first. GPS needs the exact permission before Android 12, and then refuses. */
    private static final String[] PROVIDERS = {"fused", LocationManager.NETWORK_PROVIDER, LocationManager.GPS_PROVIDER};
    /** Known for no longer than this is still where the device is. */
    private static final long FRESH_NS = TimeUnit.MINUTES.toNanos(5);
    private static final long WAIT_SECONDS = 20;

    private Place() {}

    /**
     * Degrees north and east; nothing in it while the device's location is off;
     * null if it cannot be found. Takes long: not for the main thread.
     */
    public static double[] now(Context context) {
        LocationManager manager = (LocationManager) context.getSystemService(Context.LOCATION_SERVICE);
        if (manager == null) return null;
        List<String> on = manager.getProviders(true);
        // "passive" is always on, and finds nothing by itself.
        boolean off = true;
        for (String provider : PROVIDERS) off &= !on.contains(provider);
        if (off) return new double[0];
        Location found = known(manager, on);
        if (found == null) found = wait(manager, on);
        return found == null ? null : new double[] {found.getLatitude(), found.getLongitude()};
    }

    private static Location known(LocationManager manager, List<String> on) {
        Location newest = null;
        for (String provider : PROVIDERS) {
            if (!on.contains(provider)) continue;
            try {
                Location last = manager.getLastKnownLocation(provider);
                if (last == null || SystemClock.elapsedRealtimeNanos() - last.getElapsedRealtimeNanos() > FRESH_NS) continue;
                if (newest == null || last.getElapsedRealtimeNanos() > newest.getElapsedRealtimeNanos()) newest = last;
            } catch (SecurityException | IllegalArgumentException e) {
                Log.i(TAG, "no last place from " + provider);
            }
        }
        return newest;
    }

    /** Asks all at once, and takes the first answer. */
    private static Location wait(LocationManager manager, List<String> on) {
        AtomicReference<Location> found = new AtomicReference<>();
        CountDownLatch answered = new CountDownLatch(1);
        // Every method: before Android 11 the system calls them, and they have no default there.
        LocationListener listener = new LocationListener() {
            @Override public void onLocationChanged(Location location) {
                found.compareAndSet(null, location);
                answered.countDown();
            }
            @Override public void onStatusChanged(String provider, int status, Bundle extras) {}
            @Override public void onProviderEnabled(String provider) {}
            @Override public void onProviderDisabled(String provider) {}
        };
        HandlerThread thread = new HandlerThread("place");
        thread.start();
        try {
            boolean asked = false;
            for (String provider : PROVIDERS) {
                if (!on.contains(provider)) continue;
                try {
                    manager.requestLocationUpdates(provider, 0, 0, listener, thread.getLooper());
                    asked = true;
                } catch (SecurityException | IllegalArgumentException e) {
                    Log.i(TAG, "no place from " + provider);
                }
            }
            if (asked) answered.await(WAIT_SECONDS, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        } finally {
            manager.removeUpdates(listener);
            thread.quitSafely();
        }
        return found.get();
    }
}
