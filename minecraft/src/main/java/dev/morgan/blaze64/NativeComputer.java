package dev.morgan.blaze64;

import static java.lang.foreign.ValueLayout.ADDRESS;
import static java.lang.foreign.ValueLayout.JAVA_BOOLEAN;
import static java.lang.foreign.ValueLayout.JAVA_BYTE;
import static java.lang.foreign.ValueLayout.JAVA_INT;
import static java.lang.foreign.ValueLayout.JAVA_LONG;
import static java.lang.foreign.ValueLayout.JAVA_SHORT;

import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.lang.foreign.Arena;
import java.lang.foreign.FunctionDescriptor;
import java.lang.foreign.Linker;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.SymbolLookup;
import java.lang.invoke.MethodHandle;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.HashSet;
import java.util.Set;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

/**
 * A running Blaze-64 kernel, from {@code crates/blaze_64_mc}. The signatures here must match that
 * crate's. Not thread-safe: only use this from the server thread.
 */
public final class NativeComputer implements AutoCloseable {
    public static final int SCREEN_WIDTH = 384;
    public static final int SCREEN_HEIGHT = 216;
    public static final int SCREEN_SIZE = SCREEN_WIDTH * SCREEN_HEIGHT;
    public static final int SAMPLE_RATE = 44100;

    private static final Logger LOGGER = LoggerFactory.getLogger("blaze_64");
    private static final Set<NativeComputer> OPEN = new HashSet<>();

    private static MethodHandle start;
    private static MethodHandle stop;
    private static MethodHandle isRunning;
    private static MethodHandle sendEvent;
    private static MethodHandle setMouse;
    private static MethodHandle readScreen;
    private static MethodHandle setRedstoneInput;
    private static MethodHandle redstoneOutput;
    private static MethodHandle readAudio;

    /** Whether the native library works here. If not, computers can't run on this server. */
    public static final boolean AVAILABLE = load();

    /** Null once closed. */
    private MemorySegment handle;
    private final MemorySegment buffer = Arena.ofAuto().allocate(SCREEN_SIZE);
    private int screenVersion;

    private NativeComputer(MemorySegment handle) {
        this.handle = handle;
    }

    private static boolean load() {
        String platform = System.getProperty("os.name") + " " + System.getProperty("os.arch");
        if (!platform.equals("Linux amd64")) {
            LOGGER.error("Blaze-64 computers can't run on {}, only on Linux x86_64", platform);
            return false;
        }

        try {
            Path file = Files.createTempFile("blaze_64", ".so");
            try (InputStream library = resource("/natives/linux-x86_64/libblaze_64_mc.so")) {
                Files.copy(library, file, StandardCopyOption.REPLACE_EXISTING);
                bind(SymbolLookup.libraryLookup(file, Arena.global()));
            } finally {
                // Linux keeps the loaded library's contents after the file is gone
                Files.delete(file);
            }
            return true;
        } catch (IOException | RuntimeException | LinkageError e) {
            LOGGER.error("Could not load the Blaze-64 native library", e);
            return false;
        }
    }

    static InputStream resource(String path) throws IOException {
        InputStream stream = NativeComputer.class.getResourceAsStream(path);
        if (stream == null) {
            throw new FileNotFoundException("Missing from the mod's jar: " + path);
        }
        return stream;
    }

    private static void bind(SymbolLookup library) {
        start = function(library, "blaze_start", FunctionDescriptor.of(ADDRESS, ADDRESS, JAVA_LONG));
        stop = function(library, "blaze_stop", FunctionDescriptor.ofVoid(ADDRESS));
        isRunning = function(library, "blaze_is_running", FunctionDescriptor.of(JAVA_BOOLEAN, ADDRESS));
        sendEvent = function(library, "blaze_send_event",
                FunctionDescriptor.ofVoid(ADDRESS, ADDRESS, JAVA_LONG, ADDRESS, JAVA_LONG));
        setMouse = function(library, "blaze_set_mouse",
                FunctionDescriptor.ofVoid(ADDRESS, JAVA_SHORT, JAVA_SHORT));
        readScreen = function(library, "blaze_read_screen",
                FunctionDescriptor.of(JAVA_INT, ADDRESS, ADDRESS, JAVA_INT));
        setRedstoneInput = function(library, "blaze_set_redstone_input",
                FunctionDescriptor.ofVoid(ADDRESS, JAVA_INT));
        redstoneOutput = function(library, "blaze_redstone_output", FunctionDescriptor.of(JAVA_INT, ADDRESS));
        readAudio = function(library, "blaze_read_audio",
                FunctionDescriptor.of(JAVA_LONG, ADDRESS, ADDRESS, JAVA_LONG));
    }

    private static MethodHandle function(SymbolLookup library, String name, FunctionDescriptor descriptor) {
        return Linker.nativeLinker().downcallHandle(library.findOrThrow(name), descriptor);
    }

    private static Object call(MethodHandle function, Object... arguments) {
        try {
            return function.invokeWithArguments(arguments);
        } catch (Throwable e) {
            throw new IllegalStateException("Blaze-64 native call failed", e);
        }
    }

    /** Boots a computer whose files are in the existing directory {@code root}. */
    public static NativeComputer start(Path root) {
        try (Arena arena = Arena.ofConfined()) {
            // Not allocateFrom(String), which adds a null terminator
            byte[] path = root.toAbsolutePath().toString().getBytes(StandardCharsets.UTF_8);
            NativeComputer computer = new NativeComputer((MemorySegment)
                    call(start, arena.allocateFrom(JAVA_BYTE, path), (long) path.length));
            OPEN.add(computer);
            return computer;
        }
    }

    /** Shuts the computer down in the background. */
    @Override
    public void close() {
        if (handle != null) {
            call(stop, handle);
            handle = null;
            OPEN.remove(this);
        }
    }

    public static void closeAll() {
        Set.copyOf(OPEN).forEach(NativeComputer::close);
    }

    public boolean isRunning() {
        return (boolean) call(isRunning, handle);
    }

    public void sendEvent(String name, byte[] data) {
        try (Arena arena = Arena.ofConfined()) {
            byte[] nameBytes = name.getBytes(StandardCharsets.UTF_8);
            call(sendEvent, handle,
                    arena.allocateFrom(JAVA_BYTE, nameBytes), (long) nameBytes.length,
                    arena.allocateFrom(JAVA_BYTE, data), (long) data.length);
        }
    }

    public void setMouse(int x, int y) {
        call(setMouse, handle, (short) x, (short) y);
    }

    /** Returns a new array of RGB332 pixels, or null if nothing changed since the last call. */
    public byte[] readScreen() {
        int version = (int) call(readScreen, handle, buffer, screenVersion);
        if (version == screenVersion) {
            return null;
        }
        screenVersion = version;
        return buffer.toArray(JAVA_BYTE);
    }

    /** Sets the signal strength of every side, using 4 bits for each. */
    public void setRedstoneInput(int levels) {
        call(setRedstoneInput, handle, levels);
    }

    /** The signal strength of every side, using 4 bits for each. */
    public int redstoneOutput() {
        return (int) call(redstoneOutput, handle);
    }

    /** Takes up to one tick of unsigned 8-bit mono audio. */
    public byte[] readAudio() {
        long length = (long) call(readAudio, handle, buffer, (long) SAMPLE_RATE / 20);
        return buffer.asSlice(0, length).toArray(JAVA_BYTE);
    }
}
