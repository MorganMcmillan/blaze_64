use crate::{SdlUserdata, screen};
use blaze_64::{
    byte_builder::ByteBuilder,
    cell::mut_cell::MutCell,
    driver::Driver,
    kernel::{Kernel, ProcessContext, ProcessLinker},
};
use sdl2::{event::Event, mouse::MouseButton};

/// Normalizes a given coordinate to be within `normalized_length`.
fn normalize_coordinate(x: i32, length: i32, normalized_length: i32) -> u16 {
    ((x * normalized_length) / length) as u16
}

/// Turns a position in the window into a position on the screen.
fn normalize_mouse_coordinates(mx: i32, my: i32, window: (u32, u32)) -> (u16, u16) {
    let mx = normalize_coordinate(mx, window.0 as i32, screen::FRAMEBUFFER_WIDTH as i32);
    let my = normalize_coordinate(my, window.1 as i32, screen::FRAMEBUFFER_HEIGHT as i32);
    (mx, my)
}

/// The events that programs receive for one window event, as names and data.
pub fn translate_event(event: Event, window: (u32, u32)) -> Vec<(&'static str, Vec<u8>)> {
    let key = |name, keycode: sdl2::keyboard::Keycode, repeat: bool| {
        // Programs only get keys that fit in a byte
        u8::try_from(keycode.into_i32())
            .map(|key| (name, ByteBuilder::new().u8(key).u8(repeat as u8).build()))
            .into_iter()
            .collect()
    };
    let button = |name, button: MouseButton, x, y| {
        if button == MouseButton::Unknown {
            return Vec::new();
        }
        let (mx, my) = normalize_mouse_coordinates(x, y, window);
        let data = ByteBuilder::new().u16(mx).u16(my).u8(button as u8).build();
        vec![(name, data)]
    };

    match event {
        Event::KeyDown {
            keycode: Some(keycode),
            repeat,
            ..
        } => key("key_down", keycode, repeat),
        Event::KeyUp {
            keycode: Some(keycode),
            repeat,
            ..
        } => key("key_up", keycode, repeat),
        Event::TextInput { text, .. } => text
            .chars()
            .map(|c| ("char", ByteBuilder::new().i32(c as i32).build()))
            .collect(),
        Event::MouseButtonDown {
            mouse_btn, x, y, ..
        } => button("mouse_click", mouse_btn, x, y),
        Event::MouseButtonUp {
            mouse_btn, x, y, ..
        } => button("mouse_up", mouse_btn, x, y),
        Event::MouseWheel { x, y, .. } => {
            vec![("mouse_scroll", ByteBuilder::new().i32(y).i32(x).build())]
        }
        _ => Vec::new(),
    }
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
        let window = userdata.canvas.window().size();
        let (mx, my) = normalize_mouse_coordinates(userdata.mouse_x, userdata.mouse_y, window);
        self.x = mx;
        self.y = my;
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_events_become_program_events() {
        let text = Event::TextInput {
            timestamp: 0,
            window_id: 0,
            text: "a".into(),
        };
        assert_eq!(translate_event(text, (1, 1)), [("char", vec![97, 0, 0, 0])]);

        let click = Event::MouseButtonDown {
            timestamp: 0,
            window_id: 0,
            which: 0,
            mouse_btn: MouseButton::Left,
            clicks: 1,
            x: 1151,
            y: 3,
        };
        // A window three times the size of the screen
        assert_eq!(
            translate_event(click, (1152, 648)),
            [("mouse_click", vec![127, 1, 1, 0, 1])]
        );
    }
}
