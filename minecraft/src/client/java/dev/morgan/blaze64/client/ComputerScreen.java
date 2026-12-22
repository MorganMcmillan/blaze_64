package dev.morgan.blaze64.client;

import static dev.morgan.blaze64.NativeComputer.SCREEN_HEIGHT;
import static dev.morgan.blaze64.NativeComputer.SCREEN_WIDTH;

import com.mojang.blaze3d.platform.NativeImage;
import dev.morgan.blaze64.Blaze64;
import dev.morgan.blaze64.ComputerMenu;
import dev.morgan.blaze64.Payloads.Input;
import java.util.HashSet;
import java.util.Set;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.GuiGraphicsExtractor;
import net.minecraft.client.gui.screens.inventory.AbstractContainerScreen;
import net.minecraft.client.input.CharacterEvent;
import net.minecraft.client.input.KeyEvent;
import net.minecraft.client.input.MouseButtonEvent;
import net.minecraft.client.renderer.RenderPipelines;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Mth;
import net.minecraft.world.entity.player.Inventory;

final class ComputerScreen extends AbstractContainerScreen<ComputerMenu> {
    private static final Identifier TEXTURE = Blaze64.id("computer_screen");
    private static final int MARGIN = 12;

    final DynamicTexture texture = new DynamicTexture("Blaze-64 screen", SCREEN_WIDTH, SCREEN_HEIGHT, true);
    private final Set<Integer> heldKeys = new HashSet<>();
    // The area that the computer's screen covers
    private int left;
    private int top;
    private int shownWidth;
    private int shownHeight;
    private int mouseX;
    private int mouseY;
    private boolean mouseMoved;

    ComputerScreen(ComputerMenu menu, Inventory inventory, Component title) {
        super(menu, inventory, title);
        Minecraft.getInstance().getTextureManager().register(TEXTURE, texture);
        texture.upload();
    }

    static void show(byte[] pixels) {
        if (Minecraft.getInstance().gui.screen() instanceof ComputerScreen screen
                && pixels.length == SCREEN_WIDTH * SCREEN_HEIGHT) {
            screen.setPixels(pixels);
        }
    }

    private void setPixels(byte[] pixels) {
        NativeImage image = texture.getPixels();
        for (int i = 0; i < pixels.length; i++) {
            image.setPixel(i % SCREEN_WIDTH, i / SCREEN_WIDTH, toArgb(pixels[i]));
        }
        texture.upload();
    }

    /** Expands a {@code 0bRRRGGGBB} color. */
    private static int toArgb(byte color) {
        int red = (color >> 5 & 7) * 255 / 7;
        int green = (color >> 2 & 7) * 255 / 7;
        int blue = (color & 3) * 85;
        return 0xFF000000 | red << 16 | green << 8 | blue;
    }

    @Override
    protected void init() {
        super.init();
        double scale = Math.min(
                (width - 2 * MARGIN) / (double) SCREEN_WIDTH, (height - 2 * MARGIN) / (double) SCREEN_HEIGHT);
        shownWidth = Math.max(1, (int) (SCREEN_WIDTH * scale));
        shownHeight = Math.max(1, (int) (SCREEN_HEIGHT * scale));
        left = (width - shownWidth) / 2;
        top = (height - shownHeight) / 2;
        // Without this, Minecraft doesn't send typed characters
        minecraft.textInputManager().startTextInput(this);
    }

    @Override
    public void removed() {
        super.removed();
        minecraft.textInputManager().stopTextInput(this);
        minecraft.getTextureManager().release(TEXTURE);
    }

    @Override
    public void extractBackground(GuiGraphicsExtractor graphics, int mouseX, int mouseY, float partialTick) {
        super.extractBackground(graphics, mouseX, mouseY, partialTick);
        graphics.text(font, title, left, top - font.lineHeight - 1, 0xFFFFFFFF);
        graphics.blit(RenderPipelines.GUI_TEXTURED, TEXTURE, left, top, 0, 0, shownWidth, shownHeight,
                SCREEN_WIDTH, SCREEN_HEIGHT, SCREEN_WIDTH, SCREEN_HEIGHT);
    }

    @Override
    protected void extractLabels(GuiGraphicsExtractor graphics, int mouseX, int mouseY) {
        // The title is drawn above the screen, and there is no inventory
    }

    // Input

    private static void send(int kind, int x, int y, int extra) {
        ClientPlayNetworking.send(new Input(kind, x, y, extra));
    }

    // Minecraft uses SDL like blaze_64_pc, so keycodes and mouse buttons need no conversion. Events
    // only have a byte for the key, so others (like the arrows) aren't sent.
    private static boolean isSendable(int keycode) {
        return keycode > 0 && keycode < 256;
    }

    @Override
    public boolean keyPressed(KeyEvent event) {
        if (event.isEscape()) {
            onClose();
        } else if (event.hasControlDown() && event.keycode() == 'r') {
            send(Input.RESTART, 0, 0, 0);
        } else if (isSendable(event.keycode())) {
            boolean repeat = !heldKeys.add(event.keycode());
            send(Input.KEY_DOWN, event.keycode(), 0, repeat ? 1 : 0);
        }
        // Never fall through to the inventory's shortcuts, like closing with E
        return true;
    }

    @Override
    public boolean charTyped(CharacterEvent event) {
        send(Input.CHAR, event.codepoint(), 0, 0);
        return true;
    }

    @Override
    public boolean keyReleased(KeyEvent event) {
        if (heldKeys.remove(event.keycode())) {
            send(Input.KEY_UP, event.keycode(), 0, 0);
        }
        return true;
    }

    @Override
    public void onClose() {
        // Programs would otherwise see these keys as held forever
        heldKeys.forEach(key -> send(Input.KEY_UP, key, 0, 0));
        heldKeys.clear();
        super.onClose();
    }

    private boolean isOnScreen(double x, double y) {
        return x >= left && x < left + shownWidth && y >= top && y < top + shownHeight;
    }

    private int toScreenX(double x) {
        return Mth.clamp((int) ((x - left) * SCREEN_WIDTH / shownWidth), 0, SCREEN_WIDTH - 1);
    }

    private int toScreenY(double y) {
        return Mth.clamp((int) ((y - top) * SCREEN_HEIGHT / shownHeight), 0, SCREEN_HEIGHT - 1);
    }

    @Override
    public void mouseMoved(double x, double y) {
        if (isOnScreen(x, y)) {
            mouseX = toScreenX(x);
            mouseY = toScreenY(y);
            mouseMoved = true;
        }
    }

    @Override
    protected void containerTick() {
        if (mouseMoved) {
            mouseMoved = false;
            send(Input.MOUSE_MOVE, mouseX, mouseY, 0);
        }
    }

    @Override
    public boolean mouseClicked(MouseButtonEvent event, boolean doubleClick) {
        if (isOnScreen(event.x(), event.y())) {
            send(Input.MOUSE_CLICK, toScreenX(event.x()), toScreenY(event.y()), event.button());
        }
        return true;
    }

    @Override
    public boolean mouseReleased(MouseButtonEvent event) {
        send(Input.MOUSE_UP, toScreenX(event.x()), toScreenY(event.y()), event.button());
        return true;
    }

    @Override
    public boolean mouseDragged(MouseButtonEvent event, double deltaX, double deltaY) {
        // Movement is handled by mouseMoved, and there are no items to drag
        return true;
    }

    @Override
    public boolean mouseScrolled(double x, double y, double scrollX, double scrollY) {
        send(Input.MOUSE_SCROLL, (int) Math.signum(scrollX), (int) Math.signum(scrollY), 0);
        return true;
    }
}
