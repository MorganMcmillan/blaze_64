#[rustfmt::skip]
const SPRITE: [u8; 16] = [
    0, 16, 32, 48,
    64, 255, 255, 112,
    128, 255, 255, 176,
    192, 208, 224, 240,
];

#[unsafe(no_mangle)]
fn run() -> i32 {
    let mut framebuffer = [0u8; screen::SCREEN_AREA];
    graphics::set_draw_region(
        framebuffer.as_mut_ptr(),
        screen::SCREEN_WIDTH as u32,
        screen::SCREEN_HEIGHT as u32,
    );
    let mut offset = 0;
    graphics::set_transparency_color(255);
    graphics::set_fill_pattern(u64::from_be_bytes([
        0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55,
    ]));

    loop {
        graphics::clear_draw_region(0);
        graphics::draw_filled_rectangle(100 + offset, 100, 36, 16, 255 | (7 << 8));

        offset += 1;
        screen::upload_framebuffer(&framebuffer);
        wasm_os::yield_now();
    }
}
