package dev.morgan.blaze64.client;

import dev.morgan.blaze64.Blaze64;
import dev.morgan.blaze64.NativeComputer;
import dev.morgan.blaze64.Payloads;
import java.nio.ByteBuffer;
import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.Map;
import java.util.Queue;
import java.util.concurrent.CompletableFuture;
import javax.sound.sampled.AudioFormat;
import net.minecraft.client.resources.sounds.AbstractSoundInstance;
import net.minecraft.client.resources.sounds.SoundInstance;
import net.minecraft.client.sounds.AudioStream;
import net.minecraft.client.sounds.SoundBufferLibrary;
import net.minecraft.client.sounds.SoundManager;
import net.minecraft.core.BlockPos;
import net.minecraft.resources.Identifier;
import net.minecraft.sounds.SoundSource;

/** The sound of one computer, which ends after a second of silence. */
final class ComputerSound extends AbstractSoundInstance {
    private static final Map<BlockPos, ComputerSound> PLAYING = new HashMap<>();

    private final Stream stream = new Stream();

    private ComputerSound(BlockPos pos) {
        super(Blaze64.id("computer"), SoundSource.BLOCKS, SoundInstance.createUnseededRandom());
        x = pos.getX() + 0.5;
        y = pos.getY() + 0.5;
        z = pos.getZ() + 0.5;
    }

    static void play(SoundManager soundManager, Payloads.Audio audio) {
        PLAYING.values().removeIf(sound -> !soundManager.isActive(sound));

        ComputerSound sound = PLAYING.get(audio.pos());
        if (sound != null && sound.stream.add(audio.samples())) {
            return;
        }
        sound = new ComputerSound(audio.pos());
        sound.stream.add(audio.samples());
        PLAYING.put(audio.pos(), sound);
        soundManager.play(sound);
    }

    static boolean isAnyPlaying(SoundManager soundManager) {
        return PLAYING.values().stream().anyMatch(soundManager::isActive);
    }

    @Override
    public CompletableFuture<AudioStream> getAudioStream(SoundBufferLibrary loader, Identifier id, boolean repeat) {
        return CompletableFuture.completedFuture(stream);
    }

    /** Filled by the client thread and read by the sound thread. */
    static final class Stream implements AudioStream {
        private static final int SAMPLES_PER_TICK = NativeComputer.SAMPLE_RATE / 20;
        /** Minecraft keeps 4 buffers queued, so this leaves the first sound in the last one. */
        private static final int LEAD_IN_BUFFERS = 3;
        private static final int MAX_SILENT_BUFFERS = 20;
        private static final int MAX_QUEUED_TICKS = 20;

        private final Queue<byte[]> queue = new ArrayDeque<>();
        private int leadIn = LEAD_IN_BUFFERS;
        private int silentBuffers;

        /** Returns false if the stream has already ended. */
        synchronized boolean add(byte[] samples) {
            if (silentBuffers >= MAX_SILENT_BUFFERS) {
                return false;
            }
            if (queue.size() >= MAX_QUEUED_TICKS) {
                // Playback fell behind, so skip ahead
                queue.clear();
            }
            queue.add(samples);
            return true;
        }

        @Override
        public AudioFormat getFormat() {
            return new AudioFormat(NativeComputer.SAMPLE_RATE, 8, 1, false, false);
        }

        /** Returns much less than the requested second of audio, to keep the delay short. */
        @Override
        public synchronized ByteBuffer read(int size) {
            byte[] samples = null;
            if (leadIn > 0) {
                leadIn--;
            } else {
                samples = queue.poll();
                silentBuffers = samples == null ? silentBuffers + 1 : 0;
                if (silentBuffers >= MAX_SILENT_BUFFERS) {
                    return null;
                }
            }

            ByteBuffer buffer = ByteBuffer.allocateDirect(samples == null ? SAMPLES_PER_TICK : samples.length);
            while (samples == null && buffer.hasRemaining()) {
                buffer.put((byte) 128);
            }
            if (samples != null) {
                buffer.put(samples);
            }
            return buffer.flip();
        }

        @Override
        public void close() {}
    }
}
