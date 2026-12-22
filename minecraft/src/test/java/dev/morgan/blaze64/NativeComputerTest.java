package dev.morgan.blaze64;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.locks.LockSupport;
import java.util.function.BooleanSupplier;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Runs the bundled programs through the real native library. */
class NativeComputerTest {
    private static void waitUntil(String what, BooleanSupplier condition) throws InterruptedException {
        long end = System.nanoTime() + 20_000_000_000L;
        while (!condition.getAsBoolean()) {
            assertTrue(System.nanoTime() < end, "timed out: " + what);
            Thread.sleep(5);
        }
    }

    private static void install(String program, Path root) throws IOException {
        try (InputStream stream = NativeComputer.resource(program)) {
            Files.copy(stream, root.resolve("boot.wasm"));
        }
    }

    /** Outputs its argument count, the length of its first argument, and the length of $name. */
    private static final String SHOW_ARGS = """
            (module
              (import "env" "get_argc" (func $argc (result i32)))
              (import "env" "prepare_arg" (func $arg (param i32) (result i32)))
              (import "env" "prepare_var" (func $var (param i32 i32) (result i32)))
              (import "env" "read_data" (func $read (param i32 i32)))
              (import "env" "write_file" (func $write (param i32 i32 i32) (result i32)))
              (import "env" "exit" (func $exit (param i32)))
              (import "driver_redstone" "set_output" (func $set (param i32 i32)))
              (memory (export "memory") 1)
              (data (i32.const 0) "name")
              (func (export "run") (result i32) (local $length i32)
                (call $set (i32.const 2) (call $var (i32.const 0) (i32.const 4)))
                (local.set $length (call $arg (i32.const 0)))
                (call $read (i32.const 16) (local.get $length))
                (drop (call $write (i32.const 2) (i32.const 16) (local.get $length)))
                (call $set (i32.const 1) (local.get $length))
                (call $set (i32.const 0) (call $argc))
                (call $exit (i32.const 3))
                unreachable))""";

    private static void enter(NativeComputer computer, String line) {
        line.chars().forEach(character ->
                computer.sendEvent("char", new byte[] {(byte) character, 0, 0, 0}));
        computer.sendEvent("key_down", new byte[] {'\r', 0});
    }

    @Test
    void shellRunsProgramsWithArgumentsAndVariables(@TempDir Path root) throws Exception {
        install("/bios/boot.wasm", root);
        Files.createDirectory(root.resolve("bin"));
        Files.writeString(root.resolve("bin/show.wasm"), SHOW_ARGS);

        try (NativeComputer computer = NativeComputer.start(root)) {
            // Typing is ignored until the shell has started
            waitUntil("prompt", () -> computer.readScreen() instanceof byte[] screen && !isBlank(screen));

            enter(computer, "name=a bcd");
            enter(computer, "show $name-$missing x  y");
            waitUntil("first program", () -> computer.redstoneOutput() == (3 | 6 << 4 | 5 << 8));

            // That program called exit, and the shell must carry on
            waitUntil("second program", () -> {
                // Repeated because input goes to the first program until it has exited
                enter(computer, "missing_program");
                enter(computer, "show z");
                LockSupport.parkNanos(200_000_000);
                return computer.redstoneOutput() == (1 | 1 << 4 | 5 << 8);
            });
            waitUntil("output", () -> {
                try {
                    return Files.readString(root.resolve(".shell_output")).equals("z");
                } catch (IOException e) {
                    throw new UncheckedIOException(e);
                }
            });
            assertTrue(computer.isRunning());
        }
    }

    private static boolean isBlank(byte[] screen) {
        for (byte pixel : screen) {
            if (pixel != 0) {
                return false;
            }
        }
        return true;
    }

    private static int length(String text) {
        return text.length();
    }

    @Test
    void demoUsesEveryDriver(@TempDir Path root) throws Exception {
        assertTrue(NativeComputer.AVAILABLE);
        install("/bios/demo.wasm", root);

        try (NativeComputer computer = NativeComputer.start(root)) {
            computer.setMouse(10, 2);
            byte[][] screen = {computer.readScreen()};
            waitUntil("drawing", () -> {
                byte[] changed = computer.readScreen();
                screen[0] = changed == null ? screen[0] : changed;
                return screen[0][2 * NativeComputer.SCREEN_WIDTH + 10] != 0;
            });

            // The back's input is repeated to the front
            computer.setRedstoneInput(15 << 12);
            waitUntil("redstone", () -> computer.redstoneOutput() == 15 << 8);

            computer.sendEvent("mouse_click", new byte[] {10, 0, 2, 0, 1});
            byte[][] sound = {{}};
            waitUntil("sound", () -> (sound[0] = computer.readAudio()).length > 0);
            assertEquals((byte) (128 + 32), sound[0][0]);

            // The JVM uses the same signals as wasmtime, so make sure that its own still work
            for (int i = 0; i < 100_000; i++) {
                String text = i % 1000 == 999 ? null : "text";
                if (text == null) {
                    assertThrows(NullPointerException.class, () -> length(text));
                } else {
                    assertEquals(4, length(text));
                }
            }
            System.gc();

            assertTrue(computer.isRunning());
            waitUntil("still screen", () -> computer.readScreen() == null);
            assertNull(computer.readScreen());
        }
    }
}
