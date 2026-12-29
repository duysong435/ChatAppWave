package com.chatwave.app;

import android.util.Log;
import java.io.IOException;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import org.json.JSONException;
import org.json.JSONObject;

/** What the Edge Function {@code push} hears without the app, by the key that came with a call or a message. */
final class Server {
    private static final String TAG = "Wave";
    private static final int TIMEOUT_MS = 8_000;

    private Server() {}

    /**
     * Says that a call rings here, or that the user declined it. Waits for the network. When it fails, the one who
     * calls does not hear of it, and gives up in time.
     */
    static void tell(String call, String user, String key, String address, boolean declined) {
        post(address, "call", call, "user", user, "key", key, "declined", declined);
    }

    /** Answers a message, or without a text says that it was read. Whether the server took it. Waits for the network. */
    static boolean answer(String message, String user, String key, String address, String id, String text) {
        return post(address, "message", message, "user", user, "key", key, "id", id, "text", text);
    }

    /** Names and values in turn; a value that is null is left out. */
    private static boolean post(String address, Object... parts) {
        if (address == null || !address.startsWith("https://")) return false;
        try {
            JSONObject said = new JSONObject();
            for (int i = 0; i < parts.length; i += 2) said.put((String) parts[i], parts[i + 1]);
            byte[] body = said.toString().getBytes(StandardCharsets.UTF_8);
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
                if (status != 204) Log.w(TAG, "the server refused: " + status);
                return status == 204;
            } finally {
                connection.disconnect();
            }
        } catch (IOException | JSONException | RuntimeException e) {
            Log.w(TAG, "the server was not told", e);
            return false;
        }
    }
}
