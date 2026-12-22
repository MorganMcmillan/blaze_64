mod sample_queue;

use crate::SdlUserdata;
use blaze_64::{
    cell::mut_cell::MutCell,
    driver::Driver,
    kernel::{Kernel, ProcessContext, ProcessLinker},
    system_functions,
};
use sample_queue::SampleQueue;
use sdl2::audio::{AudioDevice, AudioSpecDesired};
use std::{
    any::Any,
    ops::DerefMut,
    sync::{Arc, Mutex},
};

const AUDIO_SPEC: AudioSpecDesired = AudioSpecDesired {
    freq: Some(sample_queue::SAMPLE_RATE),
    channels: Some(2),
    samples: None,
};

pub struct AudioState {}

impl AudioState {
    pub fn new() -> Self {
        Self {}
    }
}

impl Driver<SdlUserdata> for AudioState {
    fn name(&self) -> &'static str {
        "driver_audio"
    }

    fn update(&mut self, _kernel: &'static MutCell<Kernel<SdlUserdata>>, _: &mut SdlUserdata) {}

    fn create_process_state(
        &mut self,
        _: &'static MutCell<Kernel<SdlUserdata>>,
        userdata: &mut SdlUserdata,
    ) -> Option<Box<dyn Any + Send>> {
        // A process that can't get a device runs without sound instead of crashing the host
        let device = userdata
            .audio
            .open_playback(None, &AUDIO_SPEC, |spec| SampleQueue::new())
            .inspect_err(|e| eprintln!("No audio for this process: {e}"))
            .ok()?;
        // Devices open paused
        device.resume();
        Some(Box::new(ProcessAudioState::new(device)))
    }

    fn register_functions(
        &self,
        linker: &mut ProcessLinker<SdlUserdata>,
        id: usize,
    ) -> wasmtime::Result<()> {
        let name = self.name();

        linker.func_wrap(
            name,
            "play_sound",
            move |mut ctx: ProcessContext<SdlUserdata>,
                  sound_ptr: i32,
                  sound_len: u32,
                  left_volume: i32,
                  right_volume: i32|
                  -> u32 {
                let left_volume = left_volume.min(255) as u8;
                let right_volume = right_volume.min(255) as u8;

                let sound = system_functions::get_memory(&ctx, sound_ptr, sound_len);

                // No state until the first kernel update after the process starts
                let Some(state) = ctx.data_mut().get_driver_state_mut::<ProcessAudioState>(id)
                else {
                    return 0;
                };

                state
                    .device
                    .lock()
                    .deref_mut()
                    .play(sound, left_volume, right_volume) as u32
            },
        )?;

        Ok(())
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[allow(unused)]
// SAFETY: the runtime is single-threaded (`flavor = "local"`), so the device never leaves the
// thread that opened it. Revisit this if the runtime becomes multi-threaded.
unsafe impl Send for ProcessAudioState {}

pub struct ProcessAudioState {
    device: AudioDevice<SampleQueue>,
}

impl ProcessAudioState {
    pub fn new(device: AudioDevice<SampleQueue>) -> Self {
        Self { device }
    }
}
