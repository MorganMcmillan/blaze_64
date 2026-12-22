package dev.morgan.blaze64;

import net.minecraft.core.BlockPos;
import net.minecraft.network.codec.ByteBufCodecs;
import net.minecraft.network.codec.StreamCodec;
import net.minecraft.network.protocol.common.custom.CustomPacketPayload;
import io.netty.buffer.ByteBuf;

public final class Payloads {
    private Payloads() {}

    /** The RGB332 pixels of the computer that the player has open. */
    public record Screen(byte[] pixels) implements CustomPacketPayload {
        public static final Type<Screen> TYPE = new Type<>(Blaze64.id("screen"));
        public static final StreamCodec<ByteBuf, Screen> CODEC = StreamCodec.composite(
                ByteBufCodecs.byteArray(NativeComputer.SCREEN_SIZE), Screen::pixels,
                Screen::new);

        @Override
        public Type<Screen> type() {
            return TYPE;
        }
    }

    /** Unsigned 8-bit mono audio coming from a computer. */
    public record Audio(BlockPos pos, byte[] samples) implements CustomPacketPayload {
        public static final Type<Audio> TYPE = new Type<>(Blaze64.id("audio"));
        public static final StreamCodec<ByteBuf, Audio> CODEC = StreamCodec.composite(
                BlockPos.STREAM_CODEC, Audio::pos,
                ByteBufCodecs.byteArray(NativeComputer.SAMPLE_RATE), Audio::samples,
                Audio::new);

        @Override
        public Type<Audio> type() {
            return TYPE;
        }
    }

    /**
     * Input for the computer that the player has open. Keys and buttons use SDL's numbers, like
     * {@code blaze_64_pc}.
     *
     * @param x the key, the typed character, the horizontal scroll amount, or a pixel position
     * @param y the vertical scroll amount, or a pixel position
     * @param extra the mouse button, or 1 if a key is repeating
     */
    public record Input(int kind, int x, int y, int extra) implements CustomPacketPayload {
        public static final int KEY_DOWN = 0;
        public static final int KEY_UP = 1;
        public static final int MOUSE_CLICK = 2;
        public static final int MOUSE_UP = 3;
        public static final int MOUSE_MOVE = 4;
        public static final int MOUSE_SCROLL = 5;
        public static final int RESTART = 6;
        public static final int CHAR = 7;

        public static final Type<Input> TYPE = new Type<>(Blaze64.id("input"));
        public static final StreamCodec<ByteBuf, Input> CODEC = StreamCodec.composite(
                ByteBufCodecs.VAR_INT, Input::kind,
                ByteBufCodecs.VAR_INT, Input::x,
                ByteBufCodecs.VAR_INT, Input::y,
                ByteBufCodecs.VAR_INT, Input::extra,
                Input::new);

        @Override
        public Type<Input> type() {
            return TYPE;
        }
    }
}
