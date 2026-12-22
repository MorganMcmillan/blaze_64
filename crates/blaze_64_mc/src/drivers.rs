//! The same drivers as `blaze_64_pc`, plus redstone.

use std::{any::Any, sync::Arc};

use blaze_64::{
    cell::mut_cell::MutCell,
    driver::Driver,
    kernel::{Kernel, ProcessContext, ProcessLinker},
    system_functions::get_memory,
};

use crate::{Computer, MAX_AUDIO_SAMPLES, SCREEN_SIZE};

type RegisterFn = fn(&'static str, &mut ProcessLinker<()>, Arc<Computer>) -> wasmtime::Result<()>;

struct ComputerDriver {
    name: &'static str,
    register: RegisterFn,
    computer: Arc<Computer>,
}

impl Driver<()> for ComputerDriver {
    fn name(&self) -> &'static str {
        self.name
    }

    fn register_functions(&self, linker: &mut ProcessLinker<()>, _: usize) -> wasmtime::Result<()> {
        (self.register)(self.name, linker, self.computer.clone())
    }

    fn update(&mut self, _: &'static MutCell<Kernel<()>>, _: &mut ()) {}

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

pub fn all(computer: &Arc<Computer>) -> Vec<Box<dyn Driver<()>>> {
    let drivers: [(&'static str, RegisterFn); 4] = [
        ("driver_screen", register_screen),
        ("driver_input", register_input),
        ("driver_audio", register_audio),
        ("driver_redstone", register_redstone),
    ];
    drivers
        .into_iter()
        .map(|(name, register)| {
            let computer = computer.clone();
            Box::new(ComputerDriver { name, register, computer }) as Box<dyn Driver<()>>
        })
        .collect()
}

fn register_screen(
    name: &'static str,
    linker: &mut ProcessLinker<()>,
    computer: Arc<Computer>,
) -> wasmtime::Result<()> {
    linker.func_wrap(
        name,
        "upload_framebuffer",
        move |ctx: ProcessContext<()>, framebuffer: i32| {
            let pixels = get_memory(&ctx, framebuffer, SCREEN_SIZE as u32);
            let mut state = computer.state();
            // Most programs upload constantly, and only changes are sent to players
            if *state.framebuffer != *pixels {
                state.framebuffer.copy_from_slice(pixels);
                state.screen_version = state.screen_version.wrapping_add(1).max(1);
            }
        },
    )?;
    Ok(())
}

fn register_input(
    name: &'static str,
    linker: &mut ProcessLinker<()>,
    computer: Arc<Computer>,
) -> wasmtime::Result<()> {
    let computer_y = computer.clone();
    linker.func_wrap(name, "get_mouse_x", move || computer.state().mouse.0 as i32)?;
    linker.func_wrap(name, "get_mouse_y", move || {
        computer_y.state().mouse.1 as i32
    })?;
    Ok(())
}

// shortcut: processes on one computer share a queue, so their sounds play one after another. Give
// each its own (see `create_process_state`) and mix them when programs need to overlap sounds.
fn register_audio(
    name: &'static str,
    linker: &mut ProcessLinker<()>,
    computer: Arc<Computer>,
) -> wasmtime::Result<()> {
    linker.func_wrap(
        name,
        "play_sound",
        move |ctx: ProcessContext<()>, ptr: i32, len: u32, left: i32, right: i32| -> u32 {
            let sound = get_memory(&ctx, ptr, len);
            // Minecraft can only position mono sounds in the world
            let volume = left.clamp(0, 255) as u32 + right.clamp(0, 255) as u32;

            let mut state = computer.state();
            let count = sound.len().min(MAX_AUDIO_SAMPLES - state.audio.len());
            let scaled = sound[..count].iter().map(|&s| (s as u32 * volume / 510) as u8);
            state.audio.extend(scaled);
            count as u32
        },
    )?;
    Ok(())
}

/// Sides are bottom, top, front, back, left and right. Invalid ones read 0 and ignore writes.
fn register_redstone(
    name: &'static str,
    linker: &mut ProcessLinker<()>,
    computer: Arc<Computer>,
) -> wasmtime::Result<()> {
    let output_computer = computer.clone();
    linker.func_wrap(name, "get_input", move |side: u32| -> i32 {
        if side >= 6 {
            return 0;
        }
        (computer.state().redstone_input >> (side * 4) & 15) as i32
    })?;
    linker.func_wrap(name, "set_output", move |side: u32, level: i32| {
        if side >= 6 {
            return;
        }
        let shift = side * 4;
        let mut state = output_computer.state();
        state.redstone_output =
            state.redstone_output & !(15 << shift) | (level.clamp(0, 15) as u32) << shift;
    })?;
    Ok(())
}
