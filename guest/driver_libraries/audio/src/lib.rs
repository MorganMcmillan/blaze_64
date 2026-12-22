#[link(wasm_import_module = "driver_audio")]
unsafe extern "C" {
    #[link_name = "play_sound"]
    fn extern_play_sound(
        sound_ptr: *const u8,
        sound_len: i32,
        left_volume: i32,
        right_volume: i32,
    ) -> i32;
}

/// Queues `sound` with volumes from 0 to 255. Returns how many samples were queued.
pub fn play_sound(sound: &[u8], left_volume: u8, right_volume: u8) -> i32 {
    unsafe {
        extern_play_sound(
            sound.as_ptr(),
            sound.len() as i32,
            left_volume as i32,
            right_volume as i32,
        )
    }
}
