//! Only available on the Minecraft version of Blaze-64.
//! A `redstone` event is sent to the root process whenever an input changes.

#[link(wasm_import_module = "driver_redstone")]
unsafe extern "C" {
    #[link_name = "get_input"]
    fn extern_get_input(side: i32) -> i32;

    #[link_name = "set_output"]
    fn extern_set_output(side: i32, level: i32);
}

/// A side of the computer. Left and right are from the view of someone facing its screen.
#[derive(Clone, Copy)]
pub enum Side {
    Bottom,
    Top,
    Front,
    Back,
    Left,
    Right,
}

/// The signal strength coming into `side`, from 0 to 15.
pub fn get_input(side: Side) -> i32 {
    unsafe { extern_get_input(side as i32) }
}

/// Emits a signal from `side`, with a strength from 0 to 15.
pub fn set_output(side: Side, level: i32) {
    unsafe { extern_set_output(side as i32, level) }
}
