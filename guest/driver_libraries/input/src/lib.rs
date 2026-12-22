#[link(wasm_import_module = "driver_input")]
unsafe extern "C" {
    #[link_name = "get_mouse_x"]
    fn extern_get_mouse_x() -> i32;

    #[link_name = "get_mouse_y"]
    fn extern_get_mouse_y() -> i32;
}

/// The mouse's horizontal position in framebuffer pixels.
pub fn get_mouse_x() -> i32 {
    unsafe { extern_get_mouse_x() }
}

/// The mouse's vertical position in framebuffer pixels.
pub fn get_mouse_y() -> i32 {
    unsafe { extern_get_mouse_y() }
}
