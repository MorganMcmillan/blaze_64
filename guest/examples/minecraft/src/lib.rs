//! The program that new Minecraft computers boot into. The mouse draws, keys change the color,
//! clicking beeps, and redstone from the back is repeated out of the front.

use redstone::Side;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

const BRUSH_SIZE: usize = 4;

static COLOR: AtomicU8 = AtomicU8::new(255);

extern "C" fn on_key_down(_: i32) {
    let mut key = [0];
    wasm_os::get_event_data(&mut key);
    // Spreads neighboring keys across the palette, and never picks the black background
    COLOR.store(key[0].wrapping_mul(37).max(1), Relaxed);
}

extern "C" fn on_mouse_click(_: i32) {
    // A tenth of a second of a 441Hz square wave
    let beep: [u8; 4410] = std::array::from_fn(|i| if i % 100 < 50 { 255 } else { 0 });
    audio::play_sound(&beep, 64, 64);
}

extern "C" fn on_redstone(_: i32) {
    redstone::set_output(Side::Front, redstone::get_input(Side::Back));
}

#[unsafe(no_mangle)]
fn run() -> i32 {
    let mut framebuffer = [0; screen::SCREEN_AREA];

    wasm_os::add_event_handler("key_down", on_key_down);
    wasm_os::add_event_handler("mouse_click", on_mouse_click);
    wasm_os::add_event_handler("redstone", on_redstone);
    // The input may have been set before the handler was
    on_redstone(0);

    loop {
        let mx = input::get_mouse_x() as usize;
        let my = input::get_mouse_y() as usize;
        for y in my..(my + BRUSH_SIZE).min(screen::SCREEN_HEIGHT) {
            for x in mx..(mx + BRUSH_SIZE).min(screen::SCREEN_WIDTH) {
                framebuffer[y * screen::SCREEN_WIDTH + x] = COLOR.load(Relaxed);
            }
        }

        screen::upload_framebuffer(&framebuffer);
        wasm_os::sleep(0.02);
    }
}
