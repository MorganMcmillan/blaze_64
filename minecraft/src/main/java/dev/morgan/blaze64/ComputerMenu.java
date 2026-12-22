package dev.morgan.blaze64;

import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.AbstractContainerMenu;
import net.minecraft.world.inventory.ContainerLevelAccess;
import net.minecraft.world.item.ItemStack;

/** Has no slots. Being a menu gives us distance checks and tracks who is using each computer. */
public final class ComputerMenu extends AbstractContainerMenu {
    /** Null on the client. */
    final ComputerBlockEntity computer;
    /** The last screen sent to this player. */
    byte[] sentScreen;

    ComputerMenu(int containerId, ComputerBlockEntity computer) {
        super(Blaze64.COMPUTER_MENU, containerId);
        this.computer = computer;
    }

    @Override
    public boolean stillValid(Player player) {
        return computer == null || stillValid(
                ContainerLevelAccess.create(computer.getLevel(), computer.getBlockPos()), player, Blaze64.COMPUTER);
    }

    @Override
    public ItemStack quickMoveStack(Player player, int slot) {
        return ItemStack.EMPTY;
    }
}
