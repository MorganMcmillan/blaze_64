wit_bindgen::generate!({
    path: "main.wit"
});

export!(App);

struct App;

type Framebuffer = [u8; screen::SCREEN_AREA];
static mut COLOR: u8 = 255;

fn set_pixel_idx(framebuffer: &mut Framebuffer, idx: usize, color: u8) {
    framebuffer[idx] = color;
}

fn set_pixel(framebuffer: &mut Framebuffer, x: usize, y: usize, color: u8) {
    if x >= 384 || y >= 216 {
        return;
    }

    let idx = y * 384 + x;
    set_pixel_idx(framebuffer, idx, color);
}
impl Guest for App {
    fn run() -> i32 {
        let mut frambuffer = [0; screen::SCREEN_AREA];

        wasm_os::spawn("color.wasm", &[], wasm_os::STDOUT, wasm_os::STDERR);
        wasm_os::add_event_handler("set-color", set_color);

        loop {
            let mx = input::get_mouse_x() as usize;
            let my = input::get_mouse_y() as usize;

            unsafe {
                set_pixel(&mut frambuffer, mx, my, COLOR);
                set_pixel(&mut frambuffer, mx + 1, my, COLOR);
                set_pixel(&mut frambuffer, mx, my + 1, COLOR);
                set_pixel(&mut frambuffer, mx + 1, my + 1, COLOR);
            }

            screen::upload_framebuffer(&frambuffer);
            wasm_os::yield_now();
        }
    }
}

extern "C" fn set_color(_: i32) {
    let mut color = [0];
    wasm_os::get_event_data(&mut color);
    unsafe {
        COLOR = color[0];
    }
}
