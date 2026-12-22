package dev.morgan.blaze64.client;

import com.mojang.blaze3d.platform.InputConstants;
import com.mojang.blaze3d.platform.NativeImage;
import dev.morgan.blaze64.Blaze64;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.stream.IntStream;
import net.fabricmc.fabric.api.client.gametest.v1.FabricClientGameTest;
import net.fabricmc.fabric.api.client.gametest.v1.TestInput;
import net.fabricmc.fabric.api.client.gametest.v1.context.ClientGameTestContext;
import net.fabricmc.fabric.api.client.gametest.v1.context.TestSingleplayerContext;
import net.fabricmc.fabric.api.client.gametest.v1.world.TestWorldSave;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.HorizontalDirectionalBlock;
import net.minecraft.world.level.block.RedstoneLampBlock;

/** Uses the bundled shell, and the demo that draws, beeps, and repeats redstone from back to front. */
public final class ComputerGameTest implements FabricClientGameTest {
    @Override
    public void runTest(ClientGameTestContext context) {
        TestWorldSave save;
        BlockPos computer;

        try (TestSingleplayerContext world = context.worldBuilder().create()) {
            world.getConnection().waitForChunksRender();
            save = world.getWorldSave();
            computer = world.getServer().computeOnServer(_ ->
                    world.getConnection().getServerPlayer().blockPosition().north(2).above());
            world.getServer().runOnServer(_ -> world.getConnection().getServerLevel().setBlockAndUpdate(computer,
                    Blaze64.COMPUTER.defaultBlockState()
                            .setValue(HorizontalDirectionalBlock.FACING, Direction.SOUTH)));

            context.getInput().lookAt(computer);
            context.waitTicks(5);
            context.takeScreenshot("computer_block");
            checkShellAndDemo(context);
            // The demo keeps running after its screen is closed
            checkRedstone(world, computer);
            checkRestart(context);
        }

        // Replace the shell, so that the demo runs as soon as the world loads
        try {
            Path files = folder(save).resolve("1");
            Files.copy(files.resolve("bios/bin/demo.wasm"), files.resolve("boot.wasm"));
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }

        try (TestSingleplayerContext world = save.open()) {
            world.getConnection().waitForChunksRender();
            checkRedstone(world, computer);
            check(Files.notExists(folder(save).resolve("2")), "computer lost its id after reloading");

            setBlock(world, computer, Blocks.AIR);
            context.waitTicks(20);
            check(Files.exists(folder(save).resolve("1")), "breaking a computer deleted its files");
        }
    }

    private static void checkRedstone(TestSingleplayerContext world, BlockPos computer) {
        BlockPos lamp = computer.south();
        setBlock(world, lamp, Blocks.REDSTONE_LAMP);
        for (boolean powered : new boolean[] {true, false}) {
            setBlock(world, computer.north(), powered ? Blocks.REDSTONE_BLOCK : Blocks.AIR);
            world.getServer().waitFor(_ -> world.getConnection().getServerLevel()
                    .getBlockState(lamp).getValue(RedstoneLampBlock.LIT) == powered);
        }
        setBlock(world, lamp, Blocks.AIR);
    }

    private static void checkShellAndDemo(ClientGameTestContext context) {
        TestInput input = context.getInput();
        input.pressKey(options -> options.keyUse);
        context.waitForScreen(ComputerScreen.class);
        context.waitTicks(20);

        for (String line : new String[] {
            "name=Blaze", "echo Hello, $name! The quick brown fox jumps over", "echo THE LAZY DOG 0123456789 (){}[]<>/\\|",
            "echo abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLMNOPQRSTUVWXYZ", "nothing", "demo"
        }) {
            input.typeChars(line);
            context.waitTicks(5);
            if (line.equals("demo")) {
                context.takeScreenshot("computer_shell");
            }
            input.pressKey(InputConstants.KEY_RETURN);
            context.waitTicks(10);
        }

        double width = context.computeOnClient(client -> (double) client.getWindow().getScreenWidth());
        double height = context.computeOnClient(client -> (double) client.getWindow().getScreenHeight());
        for (int i = 0; i <= 20; i++) {
            if (i == 10) {
                // Changes the color, and must not close the screen like it does for inventories
                input.pressKey(InputConstants.KEY_E);
            }
            input.setCursorPos(width * (0.3 + 0.02 * i), height * (0.3 + 0.02 * i));
            context.waitTicks(2);
        }
        input.pressMouse(InputConstants.MOUSE_BUTTON_LEFT);
        context.waitFor(client -> ComputerSound.isAnyPlaying(client.getSoundManager()));
        context.takeScreenshot("computer_screen");

        // Brush marks are 4x4 pixels. Not every mouse movement is certain to have arrived yet.
        long litPixels = countLitPixels(context);
        check(litPixels >= 15 * 16, "the drawing is too short: " + litPixels);

        input.pressKey(InputConstants.KEY_ESCAPE);
        context.waitFor(client -> client.gui.screen() == null);
        // Sounds end by themselves
        context.waitFor(client -> !ComputerSound.isAnyPlaying(client.getSoundManager()));
    }

    private static void checkRestart(ClientGameTestContext context) {
        TestInput input = context.getInput();
        // Until the client knows that the lamp is gone, it is in the way
        context.waitTicks(5);
        input.pressKey(options -> options.keyUse);
        context.waitForScreen(ComputerScreen.class);

        // TestInput never sets the modifiers of key events
        KeyEvent ctrlR = new KeyEvent(InputConstants.KEY_R, 'r', InputConstants.MOD_CONTROL);
        context.runOnClient(client -> client.gui.screen().keyPressed(ctrlR));
        context.waitTicks(20);
        // Only the shell's greeting and prompt are left
        long litPixels = countLitPixels(context);
        check(litPixels > 0 && litPixels < 15 * 16, "restarting did not clear the drawing: " + litPixels);
        context.takeScreenshot("computer_restarted");

        input.pressKey(InputConstants.KEY_ESCAPE);
        context.waitFor(client -> client.gui.screen() == null);
    }

    private static long countLitPixels(ClientGameTestContext context) {
        return context.computeOnClient(client -> {
            NativeImage image = ((ComputerScreen) client.gui.screen()).texture.getPixels();
            return IntStream.range(0, image.getWidth() * image.getHeight())
                    .filter(i -> (image.getPixel(i % image.getWidth(), i / image.getWidth()) & 0xFFFFFF) != 0)
                    .count();
        });
    }

    private static void setBlock(TestSingleplayerContext world, BlockPos pos, Block block) {
        world.getServer().runOnServer(_ ->
                world.getConnection().getServerLevel().setBlockAndUpdate(pos, block.defaultBlockState()));
    }

    private static Path folder(TestWorldSave save) {
        return save.getSaveDirectory().resolve("blaze_64");
    }

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }
}
