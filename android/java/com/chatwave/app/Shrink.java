package com.chatwave.app;

import android.graphics.SurfaceTexture;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.media.MediaMuxer;
import android.opengl.EGL14;
import android.opengl.EGLConfig;
import android.opengl.EGLContext;
import android.opengl.EGLDisplay;
import android.opengl.EGLExt;
import android.opengl.EGLSurface;
import android.opengl.GLES11Ext;
import android.opengl.GLES20;
import android.os.Build;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Log;
import android.view.Surface;
import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.FloatBuffer;
import java.util.concurrent.Semaphore;
import java.util.concurrent.TimeUnit;

/**
 * Makes a video smaller: H.264 at most 720p and 30 pictures a second. Its sound
 * is copied as it is. What it cannot do well it does not do: the caller then has
 * the video as it was.
 */
public final class Shrink {
    private static final String TAG = "Wave";
    private static final String AVC = "video/avc";
    private static final int BITS = 2_500_000;
    /** Fewer a second look worse than no video. */
    private static final int FEWEST_BITS = 350_000;
    private static final int FRAMES = 30;
    private static final long WAIT_US = 10_000;
    /** A codec that is silent for so long has stopped for good. */
    private static final long STALL_NS = 15_000_000_000L;
    private static final int TRANSFER_REQUEST_API = 31;

    private Shrink() {}

    /** Whether `to` is the video at `from`, in about `bytes` at most. Takes long. */
    public static boolean run(String from, String to, long bytes) {
        try {
            if (new Work(from, to, bytes).run()) return true;
        } catch (Exception | OutOfMemoryError e) {
            Log.w(TAG, "a video was not made smaller", e);
        }
        new File(to).delete();
        return false;
    }

    private static final class Work {
        private final String from;
        private final String to;
        private final long bytes;
        private MediaExtractor pictures;
        private MediaExtractor sound;
        private MediaCodec decoder;
        private MediaCodec encoder;
        private MediaMuxer muxer;
        private Surface input;
        private Screen screen;

        Work(String from, String to, long bytes) {
            this.from = from;
            this.to = to;
            this.bytes = bytes;
        }

        boolean run() throws Exception {
            try {
                return shrink();
            } finally {
                // Also after a failure halfway: there are few codecs for all apps.
                quietly(() -> { if (decoder != null) decoder.release(); });
                quietly(() -> { if (encoder != null) encoder.release(); });
                quietly(() -> { if (screen != null) screen.release(); });
                quietly(() -> { if (input != null) input.release(); });
                quietly(() -> { if (muxer != null) muxer.release(); });
                quietly(() -> { if (pictures != null) pictures.release(); });
                quietly(() -> { if (sound != null) sound.release(); });
            }
        }

        private boolean shrink() throws Exception {
            pictures = new MediaExtractor();
            pictures.setDataSource(from);
            int track = track(pictures, "video/");
            if (track < 0) return false;
            pictures.selectTrack(track);
            MediaFormat source = pictures.getTrackFormat(track);

            sound = new MediaExtractor();
            sound.setDataSource(from);
            int voice = track(sound, "audio/");
            MediaFormat voiceFormat = null;
            if (voice >= 0) {
                voiceFormat = sound.getTrackFormat(voice);
                // What an MP4 may hold and every phone plays.
                if (!"audio/mp4a-latm".equals(voiceFormat.getString(MediaFormat.KEY_MIME))) return false;
                sound.selectTrack(voice);
            }

            double seconds = number(source, MediaFormat.KEY_DURATION, 0) / 1e6;
            if (seconds <= 0) return false;
            long voiceBits = voice < 0 ? 0 : number(voiceFormat, MediaFormat.KEY_BIT_RATE, 192_000);
            int bits = (int) Math.min(BITS, bytes * 8 / seconds * 0.93 - voiceBits);
            if (bits < FEWEST_BITS) return false;
            // A long video gets few bits: fewer pixels look better then.
            int side = bits >= 1_200_000 ? 720 : bits >= 700_000 ? 540 : 360;

            int width = source.getInteger(MediaFormat.KEY_WIDTH);
            int height = source.getInteger(MediaFormat.KEY_HEIGHT);
            double scale = Math.min(1, (double) side / Math.min(width, height));
            // Encoders work in blocks of 16; some refuse any other size.
            int outWidth = Math.max(16, (int) Math.round(width * scale / 16) * 16);
            int outHeight = Math.max(16, (int) Math.round(height * scale / 16) * 16);

            MediaFormat target = MediaFormat.createVideoFormat(AVC, outWidth, outHeight);
            target.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
            target.setInteger(MediaFormat.KEY_BIT_RATE, bits);
            target.setInteger(MediaFormat.KEY_FRAME_RATE, FRAMES);
            target.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
            // Said in the file: a player that has to guess shows other colors.
            target.setInteger(MediaFormat.KEY_COLOR_STANDARD, MediaFormat.COLOR_STANDARD_BT709);
            target.setInteger(MediaFormat.KEY_COLOR_RANGE, MediaFormat.COLOR_RANGE_LIMITED);
            target.setInteger(MediaFormat.KEY_COLOR_TRANSFER, MediaFormat.COLOR_TRANSFER_SDR_VIDEO);
            encoder = MediaCodec.createEncoderByType(AVC);
            encoder.configure(target, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
            input = encoder.createInputSurface();
            encoder.start();
            screen = new Screen(input, outWidth, outHeight);

            // Turned by who plays it, as before, and not here too.
            int turned = (int) number(source, MediaFormat.KEY_ROTATION, 0);
            source.setInteger(MediaFormat.KEY_ROTATION, 0);
            boolean bright = isHdr(source);
            if (bright) {
                // Its colors would come out pale.
                if (Build.VERSION.SDK_INT < TRANSFER_REQUEST_API) return false;
                source.setInteger(MediaFormat.KEY_COLOR_TRANSFER_REQUEST, MediaFormat.COLOR_TRANSFER_SDR_VIDEO);
            }
            decoder = MediaCodec.createDecoderByType(source.getString(MediaFormat.KEY_MIME));
            decoder.configure(source, screen.surface(), null, 0);
            decoder.start();

            muxer = new MediaMuxer(to, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4);
            muxer.setOrientationHint(((turned % 360) + 360) % 360);

            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            boolean allRead = false;
            boolean allShown = false;
            int picturesOut = -1;
            int soundOut = -1;
            long next = Long.MIN_VALUE;
            long alive = System.nanoTime();
            while (true) {
                if (!allRead) {
                    int index = decoder.dequeueInputBuffer(0);
                    if (index >= 0) {
                        int size = pictures.readSampleData(decoder.getInputBuffer(index), 0);
                        allRead = size < 0;
                        if (allRead) {
                            decoder.queueInputBuffer(index, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM);
                        } else {
                            decoder.queueInputBuffer(index, 0, size, pictures.getSampleTime(), 0);
                            pictures.advance();
                        }
                        alive = System.nanoTime();
                    }
                }
                if (!allShown) {
                    int index = decoder.dequeueOutputBuffer(info, 0);
                    if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                        if (bright && isHdr(decoder.getOutputFormat())) return false;
                    } else if (index >= 0) {
                        allShown = (info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0;
                        // At 60 a second every other picture is left out.
                        boolean show = info.size > 0 && info.presentationTimeUs >= next;
                        decoder.releaseOutputBuffer(index, show);
                        if (show) {
                            next = info.presentationTimeUs + 1_000_000 / FRAMES - 8_000;
                            screen.draw(info.presentationTimeUs * 1000);
                        }
                        if (allShown) encoder.signalEndOfInputStream();
                        alive = System.nanoTime();
                    }
                }
                int index = encoder.dequeueOutputBuffer(info, WAIT_US);
                if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                    picturesOut = muxer.addTrack(encoder.getOutputFormat());
                    if (voice >= 0) soundOut = muxer.addTrack(voiceFormat);
                    muxer.start();
                } else if (index >= 0) {
                    boolean setup = (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0;
                    if (!setup && info.size > 0) {
                        muxer.writeSampleData(picturesOut, encoder.getOutputBuffer(index), info);
                    }
                    encoder.releaseOutputBuffer(index, false);
                    alive = System.nanoTime();
                    if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
                }
                if (System.nanoTime() - alive > STALL_NS) throw new IOException("the codecs have stopped");
            }
            if (picturesOut < 0) return false;
            if (soundOut >= 0) copySound(soundOut, voiceFormat);
            muxer.stop();
            return true;
        }

        private void copySound(int track, MediaFormat format) {
            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            ByteBuffer buffer = ByteBuffer.allocateDirect((int) number(format, MediaFormat.KEY_MAX_INPUT_SIZE, 1 << 18));
            for (int size; (size = sound.readSampleData(buffer, 0)) >= 0; sound.advance()) {
                boolean key = (sound.getSampleFlags() & MediaExtractor.SAMPLE_FLAG_SYNC) != 0;
                info.set(0, size, sound.getSampleTime(), key ? MediaCodec.BUFFER_FLAG_KEY_FRAME : 0);
                // Some begin a little before the pictures.
                if (info.presentationTimeUs >= 0) muxer.writeSampleData(track, buffer, info);
            }
        }

        private static int track(MediaExtractor file, String kind) {
            for (int i = 0; i < file.getTrackCount(); i++) {
                String mime = file.getTrackFormat(i).getString(MediaFormat.KEY_MIME);
                if (mime != null && mime.startsWith(kind)) return i;
            }
            return -1;
        }

        private static long number(MediaFormat format, String key, long otherwise) {
            if (!format.containsKey(key)) return otherwise;
            return MediaFormat.KEY_DURATION.equals(key) ? format.getLong(key) : format.getInteger(key);
        }

        private static boolean isHdr(MediaFormat format) {
            long transfer = number(format, MediaFormat.KEY_COLOR_TRANSFER, 0);
            return transfer == MediaFormat.COLOR_TRANSFER_HLG || transfer == MediaFormat.COLOR_TRANSFER_ST2084
                    || "video/dolby-vision".equals(format.getString(MediaFormat.KEY_MIME));
        }
    }

    private interface Step {
        void run() throws Exception;
    }

    private static void quietly(Step step) {
        try {
            step.run();
        } catch (Exception e) {
            Log.d(TAG, "after a video", e);
        }
    }

    /** What the decoder shows on, which draws each picture for the encoder in its size. */
    private static final class Screen {
        private static final String VERTEX = "attribute vec4 at; attribute vec4 of; uniform mat4 turn; varying vec2 spot;"
                + "void main() { gl_Position = at; spot = (turn * of).xy; }";
        private static final String FRAGMENT = "#extension GL_OES_EGL_image_external : require\n"
                + "precision mediump float; varying vec2 spot; uniform samplerExternalOES picture;"
                + "void main() { gl_FragColor = texture2D(picture, spot); }";
        private static final int EGL_RECORDABLE_ANDROID = 0x3142;

        private final EGLDisplay display;
        private final EGLContext context;
        private final EGLSurface target;
        private final SurfaceTexture texture;
        private final Surface surface;
        private final HandlerThread thread = new HandlerThread("shrink");
        private final Semaphore arrived = new Semaphore(0);
        private final float[] turn = new float[16];
        private final int turnAt;

        Screen(Surface encoder, int width, int height) throws IOException {
            display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY);
            int[] version = new int[2];
            check(EGL14.eglInitialize(display, version, 0, version, 1), "initialize");
            int[] wanted = {
                EGL14.EGL_RED_SIZE, 8, EGL14.EGL_GREEN_SIZE, 8, EGL14.EGL_BLUE_SIZE, 8,
                EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT, EGL_RECORDABLE_ANDROID, 1, EGL14.EGL_NONE};
            EGLConfig[] configs = new EGLConfig[1];
            int[] count = new int[1];
            check(EGL14.eglChooseConfig(display, wanted, 0, configs, 0, 1, count, 0) && count[0] > 0, "config");
            context = EGL14.eglCreateContext(display, configs[0], EGL14.EGL_NO_CONTEXT,
                    new int[] {EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE}, 0);
            check(!EGL14.EGL_NO_CONTEXT.equals(context), "context");
            target = EGL14.eglCreateWindowSurface(display, configs[0], encoder, new int[] {EGL14.EGL_NONE}, 0);
            check(!EGL14.EGL_NO_SURFACE.equals(target), "surface");
            check(EGL14.eglMakeCurrent(display, target, target, context), "current");

            int program = GLES20.glCreateProgram();
            GLES20.glAttachShader(program, shader(GLES20.GL_VERTEX_SHADER, VERTEX));
            GLES20.glAttachShader(program, shader(GLES20.GL_FRAGMENT_SHADER, FRAGMENT));
            GLES20.glLinkProgram(program);
            int[] linked = new int[1];
            GLES20.glGetProgramiv(program, GLES20.GL_LINK_STATUS, linked, 0);
            check(linked[0] != 0, "program");
            GLES20.glUseProgram(program);
            turnAt = GLES20.glGetUniformLocation(program, "turn");
            corners(GLES20.glGetAttribLocation(program, "at"), new float[] {-1, -1, 1, -1, -1, 1, 1, 1});
            corners(GLES20.glGetAttribLocation(program, "of"), new float[] {0, 0, 1, 0, 0, 1, 1, 1});
            GLES20.glViewport(0, 0, width, height);

            int[] name = new int[1];
            GLES20.glGenTextures(1, name, 0);
            GLES20.glBindTexture(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, name[0]);
            GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MIN_FILTER, GLES20.GL_LINEAR);
            GLES20.glTexParameteri(GLES11Ext.GL_TEXTURE_EXTERNAL_OES, GLES20.GL_TEXTURE_MAG_FILTER, GLES20.GL_LINEAR);
            thread.start();
            texture = new SurfaceTexture(name[0]);
            texture.setOnFrameAvailableListener(ignored -> arrived.release(), new Handler(thread.getLooper()));
            surface = new Surface(texture);
        }

        Surface surface() {
            return surface;
        }

        /** Draws the picture the decoder has just released. */
        void draw(long nanos) throws IOException, InterruptedException {
            check(arrived.tryAcquire(5, TimeUnit.SECONDS), "picture");
            texture.updateTexImage();
            texture.getTransformMatrix(turn);
            GLES20.glUniformMatrix4fv(turnAt, 1, false, turn, 0);
            GLES20.glDrawArrays(GLES20.GL_TRIANGLE_STRIP, 0, 4);
            EGLExt.eglPresentationTimeANDROID(display, target, nanos);
            check(EGL14.eglSwapBuffers(display, target), "swap");
        }

        void release() {
            surface.release();
            texture.release();
            thread.quitSafely();
            EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT);
            EGL14.eglDestroySurface(display, target);
            EGL14.eglDestroyContext(display, context);
            // Not the display: the app draws itself on the same one.
            EGL14.eglReleaseThread();
        }

        private static void corners(int attribute, float[] values) {
            FloatBuffer buffer = ByteBuffer.allocateDirect(values.length * 4).order(ByteOrder.nativeOrder()).asFloatBuffer();
            buffer.put(values).position(0);
            GLES20.glEnableVertexAttribArray(attribute);
            GLES20.glVertexAttribPointer(attribute, 2, GLES20.GL_FLOAT, false, 0, buffer);
        }

        private static int shader(int kind, String source) throws IOException {
            int shader = GLES20.glCreateShader(kind);
            GLES20.glShaderSource(shader, source);
            GLES20.glCompileShader(shader);
            int[] compiled = new int[1];
            GLES20.glGetShaderiv(shader, GLES20.GL_COMPILE_STATUS, compiled, 0);
            check(compiled[0] != 0, "shader");
            return shader;
        }

        private static void check(boolean fine, String what) throws IOException {
            if (!fine) throw new IOException("EGL: " + what);
        }
    }
}
