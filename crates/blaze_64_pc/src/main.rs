#![allow(static_mut_refs)]

use blaze_64::byte_builder::ByteBuilder;
use sdl2::AudioSubsystem;
use sdl2::event::Event;
use sdl2::render::Canvas;
use sdl2::video::Window;
use tokio::task::{spawn_local, yield_now};

mod audio;
mod input;
mod screen;

use crate::audio::AudioState;
use crate::input::{InputState, normalize_mouse_coordinates};
use crate::screen::ScreenState;
use blaze_64::cell::mut_cell::MutCell;
use blaze_64::kernel::Kernel;

pub struct SdlUserdata {
    pub canvas: Canvas<Window>,
    pub audio: AudioSubsystem,
    pub mouse_x: i32,
    pub mouse_y: i32,
}

const APP_NAME: &str = "blaze_64";
// const FRAMERATE: u32 = 120;

async fn create_kernel() -> wasmtime::Result<Kernel<SdlUserdata>> {
    let root_dir = app_dirs2::app_root(
        app_dirs2::AppDataType::UserData,
        &app_dirs2::AppInfo {
            name: APP_NAME,
            author: "Morgan",
        },
    )
    .expect("Could not create application directory.");

    let screenstate = Box::new(ScreenState::new());
    let inputstate = Box::new(InputState::new());
    let audiostate = Box::new(AudioState::new());

    Ok(Kernel::new(
        &root_dir,
        vec![screenstate, inputstate, audiostate],
    ))
}

#[tokio::main(flavor = "local")]
async fn main() -> wasmtime::Result<()> {
    let sdl_context = sdl2::init().unwrap();
    let video_subsystem = sdl_context.video().unwrap();

    let window = video_subsystem
        .window(
            "Blaze-64",
            screen::FRAMEBUFFER_WIDTH as u32 * 3,
            screen::FRAMEBUFFER_HEIGHT as u32 * 3,
        )
        .position_centered()
        .resizable()
        .build()
        .unwrap();

    let mut canvas = window.into_canvas().build().unwrap();

    canvas.clear();
    canvas.present();

    let mut userdata = SdlUserdata {
        canvas,
        audio: sdl_context.audio().unwrap(),
        mouse_x: 0,
        mouse_y: 0,
    };

    let kernel_cell = MutCell::new(create_kernel().await?);
    let kernel = kernel_cell.as_static_ref();

    Kernel::run_boot(kernel)
        .await
        .expect("Could not create boot process for any 'boot.wasm'");

    let join_handle = spawn_local(async move {
        let mut event_pump = sdl_context.event_pump().unwrap();

        let mouse_state = event_pump.mouse_state();
        userdata.mouse_x = mouse_state.x();
        userdata.mouse_y = mouse_state.y();

        'running: loop {
            for event in event_pump.poll_iter() {
                match event {
                    Event::Quit { .. }
                    | Event::KeyDown {
                        keycode: Some(sdl2::keyboard::Keycode::Escape),
                        ..
                    } => break 'running,
                    Event::KeyDown {
                        timestamp,
                        window_id,
                        keycode: Some(keycode),
                        scancode,
                        keymod,
                        repeat,
                    } => {
                        let key = keycode.into_i32();
                        if (0..256).contains(&key) {
                            kernel.borrow_static().send_event_to_root(
                                "key_down",
                                &ByteBuilder::new().u8(key as u8).u8(repeat as u8).build(),
                            );
                        }
                    }
                    Event::KeyUp {
                        timestamp,
                        window_id,
                        keycode: Some(keycode),
                        scancode,
                        keymod,
                        repeat,
                    } => {
                        let key = keycode.into_i32();
                        if (0..256).contains(&key) {
                            kernel.borrow_static().send_event_to_root(
                                "key_up",
                                &ByteBuilder::new().u8(key as u8).u8(repeat as u8).build(),
                            );
                        }
                    }
                    Event::TextInput { text, .. } => {
                        for character in text.chars() {
                            kernel.borrow_static().send_event_to_root(
                                "char",
                                &ByteBuilder::new().i32(character as i32).build(),
                            );
                        }
                    }
                    Event::MouseMotion { x, y, .. } => {
                        userdata.mouse_x = x;
                        userdata.mouse_y = y;
                    }
                    Event::MouseButtonDown {
                        timestamp,
                        window_id,
                        which,
                        mouse_btn,
                        clicks,
                        x,
                        y,
                    } => {
                        let btn = mouse_btn as u8;
                        if btn != 0 {
                            let btn = btn - 1;
                            let (width, height) = userdata.canvas.window().size();
                            let (mx, my) =
                                normalize_mouse_coordinates(x, y, width as i32, height as i32);
                            kernel.borrow_static().send_event_to_root(
                                "mouse_click",
                                &ByteBuilder::new()
                                    .u16(mx)
                                    .u16(my)
                                    .u8(mouse_btn as u8)
                                    .build(),
                            );
                        }
                    }
                    Event::MouseButtonUp {
                        timestamp,
                        window_id,
                        which,
                        mouse_btn,
                        clicks,
                        x,
                        y,
                    } => {
                        let btn = mouse_btn as u8;
                        if btn != 0 {
                            let btn = btn - 1;
                            let (width, height) = userdata.canvas.window().size();
                            let (mx, my) =
                                normalize_mouse_coordinates(x, y, width as i32, height as i32);
                            kernel.borrow_static().send_event_to_root(
                                "mouse_up",
                                &ByteBuilder::new()
                                    .u16(mx)
                                    .u16(my)
                                    .u8(mouse_btn as u8)
                                    .build(),
                            );
                        }
                    }
                    Event::MouseWheel {
                        timestamp,
                        window_id,
                        which,
                        x,
                        y,
                        direction,
                        precise_x,
                        precise_y,
                        mouse_x,
                        mouse_y,
                    } => {
                        kernel.borrow_static().send_event_to_root(
                            "mouse_scroll",
                            &ByteBuilder::new().i32(y).i32(x).build(),
                        );
                    }
                    _ => {}
                }
            }

            Kernel::update(kernel, &mut userdata);

            userdata.canvas.present();

            yield_now().await;
        }
    });

    join_handle.await.unwrap();

    Ok(())
}
