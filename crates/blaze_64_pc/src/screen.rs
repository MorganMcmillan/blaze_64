use crate::SdlUserdata;
use blaze_64::{
    cell::mut_cell::MutCell,
    driver::Driver,
    kernel::{Kernel, ProcessContext, ProcessLinker},
    system_functions,
};

pub const FRAMEBUFFER_WIDTH: usize = 384;
pub const FRAMEBUFFER_HEIGHT: usize = 216;
pub const FRAMEBUFFER_SIZE: usize = FRAMEBUFFER_WIDTH * FRAMEBUFFER_HEIGHT;

/// Takes a byte in the format `0bRRRGGGBB` and returns an RGB tuple, normalized to `[0, 255]`.
fn byte_to_rgb(byte: u8) -> (u8, u8, u8) {
    let r: u8 = (byte & 0b11100000) >> 5;
    let g: u8 = (byte & 0b00011100) >> 2;
    let b: u8 = byte & 0b00000011;
    (r.saturating_mul(37), g.saturating_mul(37), b * 85)
}

pub struct ScreenState {
    framebuffer: [u8; FRAMEBUFFER_SIZE],
}

impl ScreenState {
    pub fn new() -> Self {
        Self {
            framebuffer: [255; FRAMEBUFFER_SIZE],
        }
    }

    fn upload_framebuffer(&mut self, wasm_framebuffer: &[u8]) {
        // TODO: remove the need to copy memory. Maybe go back to using `set_active_framebuffer`
        for i in 0..FRAMEBUFFER_SIZE {
            self.framebuffer[i] = wasm_framebuffer[i]
        }
    }
}

impl Driver<SdlUserdata> for ScreenState {
    fn name(&self) -> &'static str {
        "driver_screen"
    }

    fn register_functions(
        &self,
        linker: &mut ProcessLinker<SdlUserdata>,
        id: usize,
    ) -> wasmtime::Result<()> {
        let name = self.name();

        linker.func_wrap(
            name,
            "upload_framebuffer",
            move |ctx: ProcessContext<SdlUserdata>, framebuffer: i32| {
                let screenstate = ctx.data().kernel.borrow_static().get_driver::<Self>(id);
                screenstate.upload_framebuffer(system_functions::get_memory(
                    &ctx,
                    framebuffer,
                    FRAMEBUFFER_SIZE as u32,
                ));
                Ok(())
            },
        )?;

        Ok(())
    }

    fn update(
        &mut self,
        _kernel: &'static MutCell<Kernel<SdlUserdata>>,
        userdata: &mut SdlUserdata,
    ) {
        let surface = sdl2::surface::Surface::from_data(
            &mut self.framebuffer,
            FRAMEBUFFER_WIDTH as u32,
            FRAMEBUFFER_HEIGHT as u32,
            FRAMEBUFFER_WIDTH as u32,
            sdl2::pixels::PixelFormatEnum::RGB332,
        )
        .unwrap();

        let texture_creator = userdata.canvas.texture_creator();
        let texture = sdl2::render::Texture::from_surface(&surface, &texture_creator).unwrap();
        userdata.canvas.copy(&texture, None, None).unwrap();
    }

    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
