package com.fastdesk.qa.micprobe;

import android.Manifest;
import android.app.Activity;
import android.app.KeyguardManager;
import android.content.pm.PackageManager;
import android.media.AudioFormat;
import android.media.AudioManager;
import android.media.AudioRecord;
import android.media.AudioRecordingConfiguration;
import android.media.MediaRecorder;
import android.net.wifi.WifiManager;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;

public final class CoreMicProbeActivity extends Activity {
    private static final String TAG = "FastDeskCoreMicQA";
    private static final int SAMPLE_RATE = 48_000;
    private static final int FRAME_SAMPLES = 960;
    private static final int FRAME_MS = 20;
    private static final int MAX_CAPTURE_MS = 5_000;
    private static final int TRANSPORT_DRAIN_MS = 100;
    private static final int VOICE_PROBE_FRAMES = 20;
    private static final int MIC_STATE_CHECK_FRAMES = 5;
    private static final int REQUEST_MIC = 1;

    private static native String nativeConnect(String ticket);
    private static native int nativeSend(short[] frame);
    private static native void nativeClose();

    private final Handler main = new Handler(Looper.getMainLooper());
    private TextView status;
    private Button microphone;
    private Button standardMicrophone;
    private Button synthetic;
    private Button stop;
    private String ticket;
    private CaptureRun current;
    private boolean resumed;
    private String automaticMode;
    private String startAfterPermission;
    private boolean lowLatencyWifi;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        setTurnScreenOn(true);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        ticket = getIntent().getStringExtra("ticket");
        getIntent().removeExtra("ticket");
        if (ticket != null && !ticket.matches("[0-9a-fA-F]{64}")) {
            ticket = null;
        }
        String mode = getIntent().getStringExtra("mode");
        getIntent().removeExtra("mode");
        lowLatencyWifi = getIntent().getBooleanExtra("low_latency_wifi", false);
        getIntent().removeExtra("low_latency_wifi");
        if (ticket != null && ("prepare".equals(mode) || "synthetic".equals(mode) || isMicrophoneMode(mode))
                && consumeApproval(mode, ticket)) {
            automaticMode = mode;
        }

        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        int padding = Math.round(32 * getResources().getDisplayMetrics().density);
        panel.setPadding(padding, padding, padding, padding);
        status = new TextView(this);
        status.setText(ticket == null ? "Launch this probe with an ADB setup ticket."
                : "Send a microphone or synthetic signal to the QA host for up to 5 seconds.");
        panel.addView(status);
        microphone = addButton(panel, "Start microphone", () -> startRun("mic"));
        standardMicrophone = addButton(panel, "Start standard microphone", () -> startRun("mic_raw"));
        synthetic = addButton(panel, "Send synthetic signal", () -> startRun("synthetic"));
        stop = addButton(panel, "Stop", this::cancelCurrent);
        refreshButtons();
        setContentView(panel);
    }

    private boolean consumeApproval(String mode, String value) {
        byte[] expected = (mode + " " + value + "\n").getBytes(StandardCharsets.US_ASCII);
        byte[] actual = new byte[expected.length];
        File approval = new File(getFilesDir(), "qa-approval");
        try (FileInputStream input = new FileInputStream(approval)) {
            int used = 0;
            while (used < actual.length) {
                int count = input.read(actual, used, actual.length - used);
                if (count < 0) {
                    return false;
                }
                used += count;
            }
            return input.read() == -1 && MessageDigest.isEqual(expected, actual) && approval.delete();
        } catch (IOException unavailable) {
            return false;
        } finally {
            Arrays.fill(expected, (byte) 0);
            Arrays.fill(actual, (byte) 0);
        }
    }

    private static boolean isMicrophoneMode(String mode) {
        return "mic".equals(mode) || "mic_raw".equals(mode) || "mic_auto".equals(mode);
    }

    private void startAutomaticIfReady() {
        if (!resumed || !hasWindowFocus() || automaticMode == null) {
            return;
        }
        String mode = automaticMode;
        automaticMode = null;
        boolean granted = checkSelfPermission(Manifest.permission.RECORD_AUDIO)
                == PackageManager.PERMISSION_GRANTED;
        if ("prepare".equals(mode)) {
            ticket = null;
            refreshButtons();
            status.setText("Preparing microphone permission.");
            if (granted) {
                status.setText("Microphone permission is ready.");
            } else {
                requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, REQUEST_MIC);
            }
        } else if (isMicrophoneMode(mode) && !granted) {
            startAfterPermission = mode;
            requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, REQUEST_MIC);
        } else {
            startRun(mode);
        }
    }

    private Button addButton(LinearLayout panel, String label, Runnable action) {
        Button button = new Button(this);
        button.setText(label);
        button.setOnClickListener(view -> action.run());
        panel.addView(button);
        return button;
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        refreshButtons();
        startAutomaticIfReady();
    }

    @Override
    protected void onPause() {
        resumed = false;
        cancelCurrent();
        super.onPause();
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused) {
            cancelCurrent();
        }
        refreshButtons();
        startAutomaticIfReady();
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request == REQUEST_MIC) {
            boolean granted = results.length == 1 && results[0] == PackageManager.PERMISSION_GRANTED;
            String approvedMode = startAfterPermission;
            startAfterPermission = null;
            if (approvedMode != null && granted) {
                automaticMode = approvedMode;
                startAutomaticIfReady();
                return;
            }
            status.setText(granted ? "Microphone permission is ready."
                    : "Microphone permission was denied.");
        }
    }

    private void refreshButtons() {
        boolean ready = resumed && hasWindowFocus() && current == null && ticket != null;
        microphone.setEnabled(ready);
        standardMicrophone.setEnabled(ready);
        synthetic.setEnabled(ready);
        stop.setEnabled(current != null && !current.cancelled);
    }

    private void cancelCurrent() {
        if (current != null) {
            current.cancel();
            status.setText("Test stopped.");
        }
        refreshButtons();
    }

    private void startRun(String mode) {
        KeyguardManager keyguard = getSystemService(KeyguardManager.class);
        if (!resumed || !hasWindowFocus() || current != null || ticket == null || keyguard.isDeviceLocked()) {
            return;
        }
        if (isMicrophoneMode(mode) && checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, REQUEST_MIC);
            return;
        }

        CaptureRun run = new CaptureRun();
        String runTicket = ticket;
        ticket = null;
        current = run;
        refreshButtons();
        status.setText("Connecting to the QA host.");
        new Thread(() -> runTest(run, runTicket, mode), "core-mic-qa").start();
    }

    private void runTest(CaptureRun run, String runTicket, String selectedMode) {
        boolean useMic = isMicrophoneMode(selectedMode);
        boolean checkVoice = "mic_auto".equals(selectedMode);
        String source = "mic_raw".equals(selectedMode) ? "mic" : useMic ? "voice_communication" : "synthetic";
        int voiceProbeFrames = 0;
        boolean fallback = false;
        boolean wifiLockHeld = false;
        AudioManager audioManager = useMic ? getSystemService(AudioManager.class) : null;
        short[] frame = new short[FRAME_SAMPLES];
        Runnable stopCapture = () -> {
            run.stopRecorder();
            run.releaseWifi();
        };
        String mode = "mic".equals(selectedMode) ? "microphone" : selectedMode;
        String result;
        boolean nativeLoaded = false;
        String route = "pending";
        String stage = "jni_load";
        String setupFailure = null;
        try {
            System.loadLibrary("fastdesk_mobile_core");
            nativeLoaded = true;
            stage = "connect";
            String connection = nativeConnect(runTicket);
            if (!"lan".equals(connection) && !"usb".equals(connection)) {
                setupFailure = connection == null ? "Native connection status unavailable" : connection;
                throw new IllegalStateException(setupFailure);
            }
            route = connection;
            run.checkActive();
            if (lowLatencyWifi && "lan".equals(route)) {
                wifiLockHeld = run.acquireWifi(getSystemService(WifiManager.class));
            }
            Log.i(TAG, "status=connected mode=" + mode + " route=" + route);
            stage = "audio_start";
            runOnUiThread(() -> {
                if (current == run && !run.cancelled) {
                    status.setText(useMic ? "Microphone active. Capture ends within 5 seconds."
                            : "Sending synthetic signal.");
                }
            });

            long started = SystemClock.elapsedRealtime();
            long deadline = started + MAX_CAPTURE_MS;
            main.postAtTime(stopCapture, SystemClock.uptimeMillis()
                    + Math.max(0, deadline - SystemClock.elapsedRealtime()));
            if (useMic) {
                run.checkMicPolicy(audioManager);
                run.startRecorder(buildRecorder("mic".equals(source) ? MediaRecorder.AudioSource.MIC
                        : MediaRecorder.AudioSource.VOICE_COMMUNICATION), deadline);
            }

            stage = "audio_uplink";
            int frames = 0;
            int packets = 0;
            int bytes = 0;
            int nonzero = 0;
            int readFrames = 0;
            long firstSendNs = 0;
            long[] sendPhaseUs = new long[MAX_CAPTURE_MS / FRAME_MS];
            while (frames < MAX_CAPTURE_MS / FRAME_MS && SystemClock.elapsedRealtime() < deadline) {
                if (useMic) {
                    if (!readFrame(run, frame, deadline)) {
                        break;
                    }
                } else {
                    long next = started + frames * FRAME_MS;
                    while (SystemClock.elapsedRealtime() < next) {
                        run.checkActive();
                        SystemClock.sleep(Math.min(5, Math.max(0, next - SystemClock.elapsedRealtime())));
                    }
                    fillSynthetic(frame, frames);
                }

                int frameNonzero = 0;
                for (short sample : frame) {
                    if (sample != 0) {
                        frameNonzero++;
                    }
                }
                if (useMic && readFrames++ % MIC_STATE_CHECK_FRAMES == 0) {
                    run.checkMicPolicy(audioManager);
                }
                if (checkVoice) {
                    voiceProbeFrames++;
                    if (frameNonzero == 0 && voiceProbeFrames < VOICE_PROBE_FRAMES) {
                        continue;
                    }
                    checkVoice = false;
                    if (frameNonzero == 0) {
                        // Source switching requires explicit mic_auto approval and a
                        // positively active, unsilenced recorder. Keep one deadline.
                        if (!run.checkMicPolicy(audioManager)) {
                            throw new MicUnavailable("recording_state_unknown");
                        }
                        run.stopRecorder();
                        run.startRecorder(buildRecorder(MediaRecorder.AudioSource.MIC), deadline);
                        source = "mic";
                        fallback = true;
                        continue;
                    }
                }
                long sendNs = SystemClock.elapsedRealtimeNanos();
                if (frames == 0) {
                    firstSendNs = sendNs;
                }
                sendPhaseUs[frames] = (sendNs - firstSendNs) / 1_000 - frames * FRAME_MS * 1_000L;
                int length = run.send(frame, deadline);
                if (length < 0) {
                    break;
                }
                frames++;
                if (length > 0) {
                    bytes += length;
                    packets++;
                }
                nonzero += frameNonzero;
            }
            run.checkActive();
            if (frames == 0 || packets == 0) {
                throw new IllegalStateException("No complete audio frames reached the Core uplink.");
            }
            stopCapture.run();
            stage = "transport_drain";
            long drainUntil = SystemClock.elapsedRealtime() + TRANSPORT_DRAIN_MS;
            while (SystemClock.elapsedRealtime() < drainUntil) {
                run.checkActive();
                SystemClock.sleep(Math.min(5, Math.max(0, drainUntil - SystemClock.elapsedRealtime())));
            }
            run.checkActive();

            Arrays.sort(sendPhaseUs, 0, frames);
            String counts = "mode=" + mode + " route=" + route + " frames=" + frames + " nonzero_samples=" + nonzero
                    + " packets_queued=" + packets + " opus_bytes=" + bytes + " source=" + source + " fallback=" + fallback
                    + " voice_probe_frames=" + voiceProbeFrames + " wifi_lock_held=" + wifiLockHeld
                    + " send_phase_p95_us=" + sendPhaseUs[frames * 95 / 100] + " send_phase_max_us=" + sendPhaseUs[frames - 1];
            if (useMic && nonzero == 0) {
                Log.i(TAG, "status=inconclusive reason=silent_input " + counts);
                result = "Captured microphone samples were all zero. Microphone audio could not be verified.\n"
                        + counts;
            } else {
                Log.i(TAG, "status=pass " + counts);
                result = "Audio test completed.\n" + counts;
            }
        } catch (MicUnavailable unavailable) {
            Log.i(TAG, "status=inconclusive reason=" + unavailable.getMessage() + " mode=" + mode
                    + " route=" + route + " source=" + source + " fallback=" + fallback);
            result = "Microphone capture stopped because the recording state did not allow this test.";
        } catch (RuntimeException | LinkageError failure) {
            Log.i(TAG, (run.cancelled ? "status=cancelled" : "status=failed") + " mode=" + mode
                    + " route=" + route + " stage=" + stage
                    + (setupFailure == null ? "" : " reason=" + setupFailure));
            result = run.cancelled ? "Test stopped." : "Test failed. " + failure.getMessage();
        } finally {
            stopCapture.run();
            main.removeCallbacks(stopCapture);
            Arrays.fill(frame, (short) 0);
            if (nativeLoaded) {
                nativeClose();
            }
        }
        String message = result;
        runOnUiThread(() -> {
            if (current == run) {
                current = null;
                status.setText(run.cancelled ? "Test stopped." : message);
                refreshButtons();
            }
        });
    }

    private static AudioRecord buildRecorder(int source) {
        int minimum = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT);
        if (minimum <= 0) {
            throw new IllegalStateException("The device does not support 48 kHz mono capture.");
        }
        AudioRecord audio = new AudioRecord.Builder()
                .setAudioSource(source)
                .setAudioFormat(new AudioFormat.Builder()
                        .setSampleRate(SAMPLE_RATE)
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                        .build())
                .setBufferSizeInBytes(Math.max(minimum, 4 * FRAME_SAMPLES * Short.BYTES))
                .build();
        if (audio.getState() != AudioRecord.STATE_INITIALIZED || audio.getSampleRate() != SAMPLE_RATE
                || audio.getChannelCount() != 1) {
            audio.release();
            throw new IllegalStateException("Could not initialize 48 kHz mono microphone capture.");
        }
        return audio;
    }

    private static boolean readFrame(CaptureRun run, short[] frame, long deadline) {
        int offset = 0;
        while (offset < FRAME_SAMPLES && SystemClock.elapsedRealtime() < deadline) {
            int count = run.read(frame, offset);
            if (count < 0) {
                throw new IllegalStateException("Microphone read failed with code " + count + ".");
            }
            if (count == 0) {
                SystemClock.sleep(2);
            }
            offset += count;
        }
        return offset == FRAME_SAMPLES;
    }

    private static void fillSynthetic(short[] frame, int slot) {
        if (slot >= 100 && slot < 200) {
            Arrays.fill(frame, (short) 0);
            return;
        }
        for (int i = 0; i < frame.length; i++) {
            int sample = slot * FRAME_SAMPLES + i;
            frame[i] = (short) (6_000 * Math.sin(2 * Math.PI * 440 * sample / SAMPLE_RATE));
        }
    }

    private static final class MicUnavailable extends RuntimeException {
        MicUnavailable(String reason) {
            super(reason);
        }
    }

    private static final class CaptureRun {
        volatile boolean cancelled;
        private AudioRecord recorder;
        private WifiManager.WifiLock wifi;

        synchronized void startRecorder(AudioRecord audio, long deadline) {
            recorder = audio;
            checkActive();
            if (SystemClock.elapsedRealtime() >= deadline) {
                throw new IllegalStateException("The microphone test time elapsed.");
            }
            audio.startRecording();
            if (audio.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING) {
                throw new IllegalStateException("The microphone could not start recording.");
            }
        }

        synchronized boolean checkMicPolicy(AudioManager manager) {
            checkActive();
            if (manager == null) {
                throw new MicUnavailable("recording_state_unknown");
            }
            if (manager.isMicrophoneMute()) {
                throw new MicUnavailable("microphone_muted");
            }
            AudioRecordingConfiguration config = recorder == null ? null : recorder.getActiveRecordingConfiguration();
            if (config != null && config.isClientSilenced()) {
                throw new MicUnavailable("recording_silenced");
            }
            return config != null;
        }

        synchronized boolean acquireWifi(WifiManager manager) {
            checkActive();
            if (manager == null) {
                return false;
            }
            try {
                wifi = manager.createWifiLock(WifiManager.WIFI_MODE_FULL_LOW_LATENCY, TAG);
                wifi.setReferenceCounted(false);
                wifi.acquire();
                return wifi.isHeld();
            } catch (RuntimeException unavailable) {
                releaseWifi();
                return false;
            }
        }

        synchronized void releaseWifi() {
            if (wifi != null) {
                if (wifi.isHeld()) {
                    wifi.release();
                }
                wifi = null;
            }
        }

        synchronized int read(short[] frame, int offset) {
            checkActive();
            if (recorder == null) {
                return 0;
            }
            return recorder.read(frame, offset, frame.length - offset, AudioRecord.READ_NON_BLOCKING);
        }

        synchronized int send(short[] frame, long deadline) {
            checkActive();
            return SystemClock.elapsedRealtime() < deadline ? nativeSend(frame) : -1;
        }

        synchronized void stopRecorder() {
            if (recorder != null) {
                try {
                    if (recorder.getRecordingState() == AudioRecord.RECORDSTATE_RECORDING) {
                        recorder.stop();
                    }
                } catch (IllegalStateException ignored) {
                    // The input device may already have gone away.
                } finally {
                    recorder.release();
                    recorder = null;
                }
            }
        }

        void cancel() {
            cancelled = true;
            stopRecorder();
            releaseWifi();
        }

        void checkActive() {
            if (cancelled) {
                throw new IllegalStateException("Test stopped.");
            }
        }
    }
}
