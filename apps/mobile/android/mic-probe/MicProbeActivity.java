package com.fastdesk.qa.micprobe;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaCodec;
import android.media.MediaFormat;
import android.media.MediaRecorder;
import android.os.Bundle;
import android.os.SystemClock;
import android.util.Log;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

public final class MicProbeActivity extends Activity {
    private static final String TAG = "FastDeskMicProbe";
    private static final String MIME = "audio/opus";
    private static final int SAMPLE_RATE = 48_000;
    private static final int FRAME_SAMPLES = 960;
    private static final int PCM_BYTES = 2;
    private static final int SECONDS = 5;
    private static final int REQUEST_MIC = 1;

    private TextView status;
    private Button start;
    private CaptureRun current;
    private boolean resumed;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        LinearLayout panel = new LinearLayout(this);
        panel.setOrientation(LinearLayout.VERTICAL);
        int padding = Math.round(24 * getResources().getDisplayMetrics().density);
        panel.setPadding(padding, padding, padding, padding);
        status = new TextView(this);
        status.setText("This probe records for up to 5 seconds and checks Android Opus locally. It keeps audio in memory.");
        panel.addView(status);
        start = new Button(this);
        start.setText("Start 5-second microphone test");
        start.setOnClickListener(view -> startCapture());
        panel.addView(start);
        setContentView(panel);
    }

    @Override
    protected void onResume() {
        super.onResume();
        resumed = true;
        start.setEnabled(current == null);
    }

    @Override
    protected void onPause() {
        resumed = false;
        start.setEnabled(false);
        if (current != null) {
            current.cancel();
            status.setText("Microphone test stopped.");
        }
        super.onPause();
    }

    @Override
    public void onRequestPermissionsResult(int request, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(request, permissions, results);
        if (request == REQUEST_MIC) {
            boolean granted = results.length == 1 && results[0] == PackageManager.PERMISSION_GRANTED;
            status.setText(granted ? "Microphone permission granted. Tap Start to record."
                    : "Microphone permission was denied. Enable it in Settings to run the probe.");
        }
    }

    private void startCapture() {
        if (!resumed || current != null) {
            return;
        }
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[] {Manifest.permission.RECORD_AUDIO}, REQUEST_MIC);
            return;
        }
        CaptureRun run = new CaptureRun();
        current = run;
        start.setEnabled(false);
        status.setText("Microphone test running. Recording stops within 5 seconds or when you leave this screen.");
        new Thread(() -> runProbe(run), "mic-probe").start();
    }

    private void runProbe(CaptureRun run) {
        short[] pcm = new short[SAMPLE_RATE * SECONDS];
        CodecResult encoded = null;
        String message;
        try {
            int samples = record(run, pcm);
            run.checkActive();
            int frameCount = samples / FRAME_SAMPLES;
            if (frameCount == 0) {
                throw new IllegalStateException("The microphone returned no complete 20 ms frames.");
            }
            int nonzero = 0;
            for (int i = 0; i < frameCount * FRAME_SAMPLES; i++) {
                if (pcm[i] != 0) {
                    nonzero++;
                }
            }
            runOnUiThread(() -> {
                if (current == run && !run.cancelled) {
                    status.setText("Recording ended. Checking Opus in memory.");
                }
            });

            encoded = encode(run, pcm, frameCount);
            CodecResult decoded = decode(run, encoded);
            run.checkActive();
            if (decoded.samples == 0) {
                throw new IllegalStateException("The Android Opus decoder produced no PCM.");
            }
            int codedBytes = 0;
            for (Packet packet : encoded.packets) {
                codedBytes += packet.bytes.length;
            }
            String metrics = "captured_frames=" + frameCount + " nonzero_samples=" + nonzero
                    + " encoded_packets=" + encoded.packets.size() + " encoded_bytes=" + codedBytes
                    + " decoded_samples=" + decoded.samples;
            Log.i(TAG, "status=pass " + metrics);
            message = "Opus test passed.\n" + metrics;
        } catch (IOException | RuntimeException error) {
            Log.i(TAG, run.cancelled ? "status=cancelled" : "status=failed");
            message = run.cancelled ? "Microphone test stopped." : "Test failed. " + error.getMessage();
        } finally {
            Arrays.fill(pcm, (short) 0);
            if (encoded != null) {
                for (Packet packet : encoded.packets) {
                    Arrays.fill(packet.bytes, (byte) 0);
                }
            }
        }
        String result = message;
        runOnUiThread(() -> {
            if (current == run) {
                current = null;
                status.setText(run.cancelled ? "Microphone test stopped." : result);
                start.setEnabled(resumed);
            }
        });
    }

    private static final class CaptureRun {
        volatile boolean cancelled;
        private AudioRecord recorder;

        synchronized void start(AudioRecord audio) {
            if (cancelled) {
                audio.release();
                checkActive();
            }
            recorder = audio;
            audio.startRecording();
            if (audio.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING) {
                throw new IllegalStateException("The microphone did not enter recording state.");
            }
        }

        synchronized int read(short[] pcm, int offset, int length) {
            checkActive();
            return recorder.read(pcm, offset, length, AudioRecord.READ_NON_BLOCKING);
        }

        synchronized void stop() {
            if (recorder != null) {
                try {
                    if (recorder.getRecordingState() == AudioRecord.RECORDSTATE_RECORDING) {
                        recorder.stop();
                    }
                } catch (IllegalStateException ignored) {
                    // An input device can disappear before cleanup.
                } finally {
                    recorder.release();
                    recorder = null;
                }
            }
        }

        void cancel() {
            cancelled = true;
            stop();
        }

        void checkActive() {
            if (cancelled) {
                throw new IllegalStateException("Microphone test stopped.");
            }
        }
    }

    private static int record(CaptureRun run, short[] pcm) {
        AudioFormat format = new AudioFormat.Builder()
                .setSampleRate(SAMPLE_RATE)
                .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                .build();
        int minimum = AudioRecord.getMinBufferSize(SAMPLE_RATE, AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT);
        if (minimum <= 0) {
            throw new IllegalStateException("The device does not support 48 kHz mono PCM capture.");
        }
        AudioRecord audio = new AudioRecord.Builder()
                .setAudioSource(MediaRecorder.AudioSource.VOICE_COMMUNICATION)
                .setAudioFormat(format)
                .setBufferSizeInBytes(Math.max(minimum, 4 * FRAME_SAMPLES * PCM_BYTES))
                .build();
        if (audio.getState() != AudioRecord.STATE_INITIALIZED || audio.getSampleRate() != SAMPLE_RATE
                || audio.getChannelCount() != 1) {
            audio.release();
            throw new IllegalStateException("Could not initialize 48 kHz mono VOICE_COMMUNICATION capture.");
        }

        try {
            run.start(audio);
            long deadline = SystemClock.elapsedRealtime() + SECONDS * 1_000L;
            int used = 0;
            while (used < pcm.length && SystemClock.elapsedRealtime() < deadline) {
                int count = run.read(pcm, used, Math.min(FRAME_SAMPLES, pcm.length - used));
                if (count < 0) {
                    throw new IllegalStateException("AudioRecord read failed with code " + count + ".");
                }
                if (count == 0) {
                    SystemClock.sleep(2);
                } else {
                    used += count;
                }
            }
            return used;
        } finally {
            run.stop();
        }
    }

    private static final class Packet {
        final byte[] bytes;
        final long ptsUs;

        Packet(byte[] bytes, long ptsUs) {
            this.bytes = bytes;
            this.ptsUs = ptsUs;
        }
    }

    private static final class CodecResult {
        final List<Packet> packets = new ArrayList<>();
        MediaFormat outputFormat;
        int samples;
    }

    private interface WritePacket {
        long write(ByteBuffer dst, int index);
    }

    private static CodecResult encode(CaptureRun run, short[] pcm, int frameCount) throws IOException {
        MediaFormat format = MediaFormat.createAudioFormat(MIME, SAMPLE_RATE, 1);
        format.setInteger(MediaFormat.KEY_BIT_RATE, 24_000);
        format.setInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT);
        MediaCodec encoder = MediaCodec.createEncoderByType(MIME);
        try {
            encoder.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
            encoder.start();
            return pump(run, encoder, true, frameCount, (input, index) -> {
                input.order(ByteOrder.LITTLE_ENDIAN);
                int offset = index * FRAME_SAMPLES;
                for (int i = 0; i < FRAME_SAMPLES; i++) {
                    input.putShort(pcm[offset + i]);
                }
                return index * 20_000L;
            });
        } finally {
            encoder.release();
        }
    }

    private static CodecResult decode(CaptureRun run, CodecResult encoded) throws IOException {
        if (encoded.outputFormat == null || encoded.packets.isEmpty()) {
            throw new IllegalStateException("The Android Opus encoder yielded no output format or packets.");
        }
        MediaCodec decoder = MediaCodec.createDecoderByType(MIME);
        try {
            decoder.configure(encoded.outputFormat, null, null, 0);
            decoder.start();
            return pump(run, decoder, false, encoded.packets.size(), (input, index) -> {
                Packet packet = encoded.packets.get(index);
                input.put(packet.bytes);
                return packet.ptsUs;
            });
        } finally {
            decoder.release();
        }
    }

    private static CodecResult pump(CaptureRun run, MediaCodec codec, boolean encoding,
            int packetCount, WritePacket packetWriter) {
        CodecResult result = new CodecResult();
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        int supplied = 0;
        long lastPts = 0;
        long deadline = SystemClock.elapsedRealtime() + 5_000;
        while (SystemClock.elapsedRealtime() < deadline) {
            run.checkActive();
            if (supplied <= packetCount) {
                int index = codec.dequeueInputBuffer(0);
                if (index >= 0) {
                    if (supplied == packetCount) {
                        codec.queueInputBuffer(index, 0, 0, lastPts + 20_000,
                                MediaCodec.BUFFER_FLAG_END_OF_STREAM);
                    } else {
                        ByteBuffer input = codec.getInputBuffer(index);
                        if (input == null) {
                            throw new IllegalStateException("Opus MediaCodec provided no input buffer.");
                        }
                        input.clear();
                        lastPts = packetWriter.write(input, supplied);
                        codec.queueInputBuffer(index, 0, input.position(), lastPts, 0);
                    }
                    supplied++;
                }
            }
            int index = codec.dequeueOutputBuffer(info, 10_000);
            if (index == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) {
                result.outputFormat = codec.getOutputFormat();
                if (!encoding && (result.outputFormat.getInteger(MediaFormat.KEY_SAMPLE_RATE) != SAMPLE_RATE
                        || result.outputFormat.getInteger(MediaFormat.KEY_CHANNEL_COUNT) != 1
                        || result.outputFormat.getInteger(MediaFormat.KEY_PCM_ENCODING, AudioFormat.ENCODING_PCM_16BIT)
                            != AudioFormat.ENCODING_PCM_16BIT)) {
                    throw new IllegalStateException("Opus decoder did not return 48 kHz mono PCM16.");
                }
            } else if (index >= 0) {
                try {
                    boolean data = info.size > 0 && (info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) == 0;
                    if (data && encoding) {
                        ByteBuffer output = codec.getOutputBuffer(index);
                        if (output == null) {
                            throw new IllegalStateException("Opus MediaCodec provided no output buffer.");
                        }
                        output.position(info.offset);
                        output.limit(info.offset + info.size);
                        byte[] bytes = new byte[info.size];
                        output.get(bytes);
                        result.packets.add(new Packet(bytes, info.presentationTimeUs));
                    } else if (data) {
                        result.samples += info.size / PCM_BYTES;
                    }
                } finally {
                    codec.releaseOutputBuffer(index, false);
                }
                if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) {
                    return result;
                }
            }
        }
        throw new IllegalStateException("Timed out waiting for Android Opus MediaCodec.");
    }
}
