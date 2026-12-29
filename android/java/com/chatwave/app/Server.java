package com.chatwave.app;

import android.util.Log;
import java.io.IOException;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import org.json.JSONException;
import org.json.JSONObject;

/** What the Edge Function {@code push} hears of a call without the app, by the key that came with the call. */
final class Server {
    private static final String TAG = "ChatWave";
    private static final int TIMEOUT_MS = 4_000;

    private Server() {}

    /** Says that a call rings here, or that the user declined it. Waits for the network. */
    static void tell(String call, String user, String key, String address, boolean declined) {
        if (address == null || !address.startsWith("https://")) return;
        try {
            byte[] body = new JSONObject()
                    .put("call", call)
                    .put("user", user)
                    .put("key", key)
                    .put("declined", declined)
                    .toString()
                    .getBytes(StandardCharsets.UTF_8);
            HttpURLConnection connection = (HttpURLConnection) new URL(address).openConnection();
            try {
                connection.setConnectTimeout(TIMEOUT_MS);
                connection.setReadTimeout(TIMEOUT_MS);
                connection.setRequestMethod("POST");
                connection.setRequestProperty("Content-Type", "application/json");
                connection.setDoOutput(true);
                try (OutputStream out = connection.getOutputStream()) {
                    out.write(body);
                }
                int status = connection.getResponseCode();
                if (status != 204) Log.w(TAG, "about a call: " + status);
            } finally {
                connection.disconnect();
            }
        } catch (IOException | JSONException | RuntimeException e) {
            // The one who calls does not hear of it, and gives up in time.
            Log.w(TAG, "the server was not told about a call", e);
        }
    }
}
