//! Plays a WAV file: `play my song.wav`. Q stops it.

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use screen::{SCREEN_AREA, SCREEN_HEIGHT, SCREEN_WIDTH};
use wasm_os::fs;

const FRAMES_PER_READ: usize = 4096;
/// `seek` relative to the current position
const SEEK_CURRENT: u8 = 2;

static STOPPED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_key_down(_: i32) {
    let mut key = [0];
    wasm_os::get_event_data(&mut key);
    if key == *b"q" {
        STOPPED.store(true, Relaxed);
    }
}

/// Reads until `buffer` is full or the file ends. Returns how much was read.
fn read_full(file: i32, buffer: &mut [u8]) -> usize {
    let mut length = 0;
    while length < buffer.len() {
        match fs::read(file, &mut buffer[length..]) {
            read @ 1.. => length += read as usize,
            _ => break,
        }
    }
    length
}

fn read_array<const N: usize>(file: i32) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    (read_full(file, &mut bytes) == N).then_some(bytes)
}

/// Moves to the start of the audio. Returns its channel count and length in bytes.
fn read_header(file: i32) -> Result<(usize, usize), &'static str> {
    const INVALID: &str = "not a WAV file";

    let riff: [u8; 12] = read_array(file).ok_or(INVALID)?;
    if &riff[..4] != b"RIFF" || &riff[8..] != b"WAVE" {
        return Err(INVALID);
    }

    let mut channels = None;
    loop {
        let [a, b, c, d, size @ ..] = read_array::<8>(file).ok_or(INVALID)?;
        let mut size = u32::from_le_bytes(size);
        match &[a, b, c, d] {
            b"data" => return Ok((channels.ok_or(INVALID)?, size as usize)),
            b"fmt " => {
                let format: [u8; 16] = read_array(file).ok_or(INVALID)?;
                size = size.checked_sub(16).ok_or(INVALID)?;

                let u16_at = |i| u16::from_le_bytes([format[i], format[i + 1]]);
                let rate = u32::from_le_bytes([format[4], format[5], format[6], format[7]]);
                // shortcut: other formats are refused, convert them here when they are needed
                if (u16_at(0), rate, u16_at(14)) != (1, 44100, 8) || !(1..=2).contains(&u16_at(2)) {
                    return Err("only 8-bit PCM at 44100 Hz with 1 or 2 channels is supported");
                }
                channels = Some(u16_at(2) as usize);
            }
            _ => {}
        }
        // Chunks are padded to an even size
        let skipped = size.checked_add(size % 2).and_then(|size| i32::try_from(size).ok());
        fs::seek(file, skipped.ok_or(INVALID)?, SEEK_CURRENT);
    }
}

/// Waits for room in the queue as needed.
fn queue(mut samples: &[u8]) {
    loop {
        samples = &samples[audio::play_sound(samples, 255, 255) as usize..];
        if samples.is_empty() {
            return;
        }
        wasm_os::sleep(0.02);
    }
}

fn show(name: &str) {
    let mut framebuffer: Box<[u8; SCREEN_AREA]> = vec![0; SCREEN_AREA].try_into().unwrap();
    graphics::set_draw_region(framebuffer.as_mut_ptr(), SCREEN_WIDTH as u32, SCREEN_HEIGHT as u32);

    let lines = [b"Playing".as_slice()]
        .into_iter()
        .chain(name.as_bytes().chunks(SCREEN_WIDTH / 8))
        .chain([b"".as_slice(), b"Press Q to stop"]);
    for (i, line) in lines.enumerate() {
        graphics::draw_text(line, 0, i as i32 * 8, 255, 0);
    }
    screen::upload_framebuffer(&framebuffer);
}

fn play(name: &str) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("usage: play file.wav");
    }
    let file = fs::open(name, 0);
    if file == 0 {
        return Err("file not found");
    }
    let (channels, mut remaining) = read_header(file)?;

    // The device isn't ready until shortly after a program starts, and may not exist at all
    let ready = (0..100).any(|_| {
        wasm_os::sleep(0.02);
        audio::play_sound(&[0], 255, 255) == 1
    });
    if !ready {
        return Err("no audio device");
    }

    wasm_os::add_event_handler("key_down", on_key_down);
    show(name);

    // The queue rests at 0 but WAV files rest at 128. Jumping between those makes a loud pop.
    let mut ramp: [u8; 4096] = std::array::from_fn(|i| (i / 32) as u8);
    queue(&ramp);

    let mut bytes = vec![0; FRAMES_PER_READ * channels];
    while !STOPPED.load(Relaxed) {
        let wanted = remaining.min(bytes.len());
        let length = read_full(file, &mut bytes[..wanted]);
        if length < channels {
            break;
        }
        remaining -= length;

        // shortcut: stereo is mixed down, because `play_sound` only takes mono samples. Queue both
        // channels when a driver function accepts them.
        let mono: Vec<u8> = bytes[..length]
            .chunks_exact(channels)
            .map(|frame| (frame.iter().map(|&s| s as usize).sum::<usize>() / channels) as u8)
            .collect();
        queue(&mono);
    }

    ramp.reverse();
    queue(&ramp);
    // The queue is lost when this program ends, and holds less than this
    wasm_os::sleep(0.5);
    Ok(())
}

#[unsafe(no_mangle)]
fn run() -> i32 {
    // The shell splits names that have spaces
    let name = wasm_os::args().join(&b' ');
    let Err(error) = play(&String::from_utf8_lossy(&name)) else {
        return 0;
    };
    fs::write(wasm_os::STDERR, &mut format!("{error}\n").into_bytes());
    1
}
