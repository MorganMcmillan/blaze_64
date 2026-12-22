package dev.morgan.blaze64;

import java.io.IOException;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;
import net.fabricmc.fabric.api.networking.v1.PlayerLookup;
import net.fabricmc.fabric.api.networking.v1.ServerPlayNetworking;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.network.chat.Component;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.level.ServerPlayer;
import net.minecraft.util.Mth;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.block.HorizontalDirectionalBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.storage.LevelResource;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

public final class ComputerBlockEntity extends BlockEntity implements MenuProvider {
    private static final Logger LOGGER = LoggerFactory.getLogger("blaze_64");
    private static final LevelResource COMPUTERS_DIR = new LevelResource("blaze_64");
    private static final double AUDIO_RANGE = 16;

    /** Names this computer's folder. 0 until it first boots. */
    private int id;
    /** Null while off, though one that isn't null may have stopped by itself. */
    private NativeComputer computer;
    /** Computers turn on when loaded, but stay off if their program ends. */
    private boolean booted;
    /** Never modified, because sent packets share it. */
    private byte[] screen = new byte[NativeComputer.SCREEN_SIZE];
    private int redstoneOutput;

    public ComputerBlockEntity(BlockPos pos, BlockState state) {
        super(Blaze64.COMPUTER_ENTITY, pos, state);
    }

    // Lifecycle

    private void boot(ServerLevel level) {
        shutDown();
        booted = true;
        if (!NativeComputer.AVAILABLE) {
            return;
        }

        try {
            computer = NativeComputer.start(prepareFolder(level));
            updateRedstoneInput();
        } catch (IOException e) {
            LOGGER.error("Could not prepare the files of the computer at {}", worldPosition, e);
        }
    }

    void bootIfOff(ServerLevel level) {
        if (computer == null || !computer.isRunning()) {
            boot(level);
        }
    }

    private void shutDown() {
        if (computer != null) {
            computer.close();
            computer = null;
        }
        booted = false;
    }

    @Override
    public void setRemoved() {
        shutDown();
        super.setRemoved();
    }

    private Path prepareFolder(ServerLevel level) throws IOException {
        Path computers = level.getServer().getWorldPath(COMPUTERS_DIR);
        Files.createDirectories(computers);
        if (id == 0) {
            id = createUnusedFolder(computers);
            setChanged();
        }

        Path root = computers.resolve(Integer.toString(id));
        // The kernel prefers boot.wasm and rom/boot.wasm, so players can replace the shell
        install("/bios/boot.wasm", root.resolve("bios/boot.wasm"));
        install("/bios/demo.wasm", root.resolve("bios/bin/demo.wasm"));
        install("/bios/play.wasm", root.resolve("bios/bin/play.wasm"));
        return root;
    }

    private static void install(String resource, Path file) throws IOException {
        if (Files.notExists(file)) {
            Files.createDirectories(file.getParent());
            try (InputStream program = NativeComputer.resource(resource)) {
                Files.copy(program, file);
            }
        }
    }

    private static int createUnusedFolder(Path computers) throws IOException {
        for (int id = 1; ; id++) {
            try {
                Files.createDirectory(computers.resolve(Integer.toString(id)));
                return id;
            } catch (FileAlreadyExistsException _) {
                // Belongs to another computer, or one that was broken
            }
        }
    }

    @Override
    protected void loadAdditional(ValueInput input) {
        super.loadAdditional(input);
        id = input.getIntOr("ComputerId", 0);
    }

    @Override
    protected void saveAdditional(ValueOutput output) {
        super.saveAdditional(output);
        output.putInt("ComputerId", id);
    }

    // Updates

    void tick(ServerLevel level) {
        if (!booted) {
            boot(level);
        }

        int newOutput = 0;
        if (computer != null) {
            byte[] samples = computer.readAudio();
            if (samples.length > 0) {
                Payloads.Audio audio = new Payloads.Audio(worldPosition, samples);
                for (ServerPlayer player : PlayerLookup.around(level, worldPosition, AUDIO_RANGE)) {
                    ServerPlayNetworking.send(player, audio);
                }
            }
            if (computer.isRunning()) {
                newOutput = computer.redstoneOutput();
            }
        }
        if (newOutput != redstoneOutput) {
            redstoneOutput = newOutput;
            level.updateNeighborsAt(worldPosition, Blaze64.COMPUTER, null);
        }

        sendScreen(level);
    }

    private void sendScreen(ServerLevel level) {
        List<ServerPlayer> viewers = level.players().stream()
                .filter(player -> player.containerMenu instanceof ComputerMenu menu && menu.computer == this)
                .toList();
        if (viewers.isEmpty()) {
            return;
        }

        byte[] newScreen = computer == null ? null : computer.readScreen();
        if (newScreen != null) {
            screen = newScreen;
        }
        for (ServerPlayer player : viewers) {
            ComputerMenu menu = (ComputerMenu) player.containerMenu;
            if (menu.sentScreen != screen) {
                menu.sentScreen = screen;
                ServerPlayNetworking.send(player, new Payloads.Screen(screen));
            }
        }
    }

    // Redstone

    /** In the order used by the redstone driver. Left and right are from the front's view. */
    private Direction[] sides() {
        Direction front = getBlockState().getValue(HorizontalDirectionalBlock.FACING);
        return new Direction[] {
            Direction.DOWN, Direction.UP, front, front.getOpposite(),
            front.getClockWise(), front.getCounterClockWise()
        };
    }

    void updateRedstoneInput() {
        if (computer == null) {
            return;
        }
        Direction[] sides = sides();
        int levels = 0;
        for (int i = 0; i < sides.length; i++) {
            BlockPos neighbor = worldPosition.relative(sides[i]);
            if (level.isLoaded(neighbor)) {
                levels |= Mth.clamp(level.getSignal(neighbor, sides[i]), 0, 15) << (i * 4);
            }
        }
        computer.setRedstoneInput(levels);
    }

    int getRedstoneOutput(Direction side) {
        return redstoneOutput >> (Arrays.asList(sides()).indexOf(side) * 4) & 15;
    }

    // Player input

    /** Sends the same events as {@code blaze_64_pc}. The values come from clients, so check them. */
    void handleInput(Payloads.Input input) {
        if (input.kind() == Payloads.Input.RESTART) {
            boot((ServerLevel) level);
            return;
        }
        if (computer == null) {
            return;
        }

        ByteBuffer data = ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN);
        int x = Mth.clamp(input.x(), 0, NativeComputer.SCREEN_WIDTH - 1);
        int y = Mth.clamp(input.y(), 0, NativeComputer.SCREEN_HEIGHT - 1);
        String event;
        switch (input.kind()) {
            case Payloads.Input.KEY_DOWN, Payloads.Input.KEY_UP -> {
                event = input.kind() == Payloads.Input.KEY_DOWN ? "key_down" : "key_up";
                data.put((byte) input.x()).put((byte) (input.extra() == 1 ? 1 : 0));
            }
            case Payloads.Input.CHAR -> {
                event = "char";
                data.putInt(input.x());
            }
            case Payloads.Input.MOUSE_CLICK, Payloads.Input.MOUSE_UP -> {
                event = input.kind() == Payloads.Input.MOUSE_CLICK ? "mouse_click" : "mouse_up";
                computer.setMouse(x, y);
                data.putShort((short) x).putShort((short) y).put((byte) input.extra());
            }
            case Payloads.Input.MOUSE_SCROLL -> {
                event = "mouse_scroll";
                data.putInt(input.y()).putInt(input.x());
            }
            case Payloads.Input.MOUSE_MOVE -> {
                computer.setMouse(x, y);
                return;
            }
            default -> {
                return;
            }
        }
        computer.sendEvent(event, Arrays.copyOf(data.array(), data.position()));
    }

    // Menu

    @Override
    public Component getDisplayName() {
        return Component.translatable("container.blaze_64.computer", id);
    }

    @Override
    public ComputerMenu createMenu(int containerId, Inventory inventory, Player player) {
        return new ComputerMenu(containerId, this);
    }
}
