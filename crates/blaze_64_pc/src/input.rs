use crate::{SdlUserdata, screen};
use blaze_64::{
    byte_builder::ByteBuilder,
    cell::mut_cell::MutCell,
    driver::Driver,
    kernel::{Kernel, ProcessContext, ProcessLinker},
};

/// Normalizes a given coordinate to be within `normalized_length`.
fn normalize_coordinate(x: i32, length: i32, normalized_length: i32) -> u16 {
    ((x * normalized_length) / length) as u16
}

pub fn send_mouse_event(
    kernel: &MutCell<Kernel<SdlUserdata>>,
    name: &str,
    mx: u16,
    my: u16,
    button: u8,
) {
    kernel
        .borrow_static()
        .send_event_to_root(name, &ByteBuilder::new().u16(mx).u16(my).u8(button).build());
}

pub fn normalize_mouse_coordinates(
    mx: i32,
    my: i32,
    screen_width: i32,
    screen_height: i32,
) -> (u16, u16) {
    let mx = normalize_coordinate(mx, screen_width, screen::FRAMEBUFFER_WIDTH as i32);
    let my = normalize_coordinate(my, screen_height, screen::FRAMEBUFFER_HEIGHT as i32);
    (mx, my)
}

pub struct InputState {
    pub x: u16,
    pub y: u16,
}

impl InputState {
    pub fn new() -> Self {
        Self { x: 0, y: 0 }
    }
}

impl Driver<SdlUserdata> for InputState {
    fn name(&self) -> &'static str {
        "driver_input"
    }

    fn register_functions(
        &self,
        linker: &mut ProcessLinker<SdlUserdata>,
        id: usize,
    ) -> wasmtime::Result<()> {
        let name = self.name();

        linker.func_wrap(
            name,
            "get_mouse_x",
            move |ctx: ProcessContext<SdlUserdata>| {
                let mousestate = ctx.data().kernel.borrow_static().get_driver::<Self>(id);
                mousestate.x as i32
            },
        )?;

        linker.func_wrap(
            name,
            "get_mouse_y",
            move |ctx: ProcessContext<SdlUserdata>| {
                let mousestate = ctx.data().kernel.borrow_static().get_driver::<Self>(id);
                mousestate.y as i32
            },
        )?;

        Ok(())
    }

    fn update(&mut self, kernel: &MutCell<Kernel<SdlUserdata>>, userdata: &mut SdlUserdata) {
        let (width, hegiht) = userdata.canvas.window().size();
        let (mx, my) = normalize_mouse_coordinates(
            userdata.mouse_x,
            userdata.mouse_y,
            width as i32,
            hegiht as i32,
        );
        self.x = mx;
        self.y = my;
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
