package dev.morgan.blaze64;

import net.fabricmc.api.ModInitializer;
import net.fabricmc.fabric.api.creativetab.v1.CreativeModeTabEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.networking.v1.PayloadTypeRegistry;
import net.fabricmc.fabric.api.networking.v1.ServerPlayNetworking;
import net.fabricmc.fabric.api.object.builder.v1.block.entity.FabricBlockEntityTypeBuilder;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.inventory.MenuType;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTabs;
import net.minecraft.world.item.Item;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.state.BlockBehaviour;

public final class Blaze64 implements ModInitializer {
    private static final Identifier COMPUTER_ID = id("computer");

    public static final ComputerBlock COMPUTER = Registry.register(BuiltInRegistries.BLOCK, COMPUTER_ID,
            new ComputerBlock(BlockBehaviour.Properties.of()
                    .setId(ResourceKey.create(Registries.BLOCK, COMPUTER_ID))
                    .strength(2)
                    .sound(SoundType.METAL)));

    public static final BlockItem COMPUTER_ITEM = Registry.register(BuiltInRegistries.ITEM, COMPUTER_ID,
            new BlockItem(COMPUTER, new Item.Properties()
                    .setId(ResourceKey.create(Registries.ITEM, COMPUTER_ID))
                    .useBlockDescriptionPrefix()));

    public static final BlockEntityType<ComputerBlockEntity> COMPUTER_ENTITY = Registry.register(
            BuiltInRegistries.BLOCK_ENTITY_TYPE, COMPUTER_ID,
            FabricBlockEntityTypeBuilder.create(ComputerBlockEntity::new, COMPUTER).build());

    public static final MenuType<ComputerMenu> COMPUTER_MENU = Registry.register(BuiltInRegistries.MENU, COMPUTER_ID,
            new MenuType<>((containerId, _) -> new ComputerMenu(containerId, null), FeatureFlags.VANILLA_SET));

    public static Identifier id(String path) {
        return Identifier.fromNamespaceAndPath("blaze_64", path);
    }

    @Override
    public void onInitialize() {
        CreativeModeTabEvents.modifyOutputEvent(CreativeModeTabs.REDSTONE_BLOCKS)
                .register(output -> output.accept(COMPUTER_ITEM));

        PayloadTypeRegistry.clientboundPlay().register(Payloads.Screen.TYPE, Payloads.Screen.CODEC);
        PayloadTypeRegistry.clientboundPlay().register(Payloads.Audio.TYPE, Payloads.Audio.CODEC);
        PayloadTypeRegistry.serverboundPlay().register(Payloads.Input.TYPE, Payloads.Input.CODEC);

        ServerPlayNetworking.registerGlobalReceiver(Payloads.Input.TYPE, (input, context) -> {
            // The menu checks that the player is still near the computer
            if (context.player().containerMenu instanceof ComputerMenu menu && menu.computer != null) {
                menu.computer.handleInput(input);
            }
        });

        ServerLifecycleEvents.SERVER_STOPPED.register(_ -> NativeComputer.closeAll());
    }
}
