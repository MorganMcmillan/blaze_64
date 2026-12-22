package dev.morgan.blaze64.client;

import dev.morgan.blaze64.Blaze64;
import dev.morgan.blaze64.Payloads;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.networking.v1.ClientPlayNetworking;
import net.minecraft.client.gui.screens.MenuScreens;

public final class Blaze64Client implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        MenuScreens.register(Blaze64.COMPUTER_MENU, ComputerScreen::new);

        ClientPlayNetworking.registerGlobalReceiver(Payloads.Screen.TYPE, (payload, _) ->
                ComputerScreen.show(payload.pixels()));
        ClientPlayNetworking.registerGlobalReceiver(Payloads.Audio.TYPE, (payload, context) ->
                ComputerSound.play(context.client().getSoundManager(), payload));
    }
}
