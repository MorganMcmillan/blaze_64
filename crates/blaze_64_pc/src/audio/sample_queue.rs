use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex, Weak},
};

use sdl2::audio::AudioCallback;

pub const SAMPLE_RATE: i32 = 44100;
const MAX_SAMPLES: usize = 32768;

fn split_sample(sample: u8, left_volume: u8, right_volue: u8) -> (u8, u8) {
    fn scale_sample(sample: u8, volume: u8) -> u8 {
        ((sample as u32 * volume as u32) / 255) as u8
    }
    (
        scale_sample(sample, left_volume),
        scale_sample(sample, right_volue),
    )
}

pub struct SampleQueue {
    buffer: [u8; MAX_SAMPLES],
    tail: u16,
    length: u16,
    // A sample that was possibly skipped while being added to the queue
    skipped_right: Option<u8>,
}

impl SampleQueue {
    pub fn new() -> Self {
        Self {
            buffer: [0; MAX_SAMPLES],
            tail: 0,
            length: 0,
            skipped_right: None,
        }
    }

    fn push(&mut self, sample: u8) -> bool {
        if self.length == MAX_SAMPLES as u16 {
            return false;
        }

        let head = (self.tail + self.length) % MAX_SAMPLES as u16;
        self.buffer[head as usize] = sample;
        self.length += 1;

        true
    }

    fn pop(&mut self) -> Option<u8> {
        if self.length == 0 {
            return None;
        }

        let value = self.buffer[self.tail as usize];

        self.tail = (self.tail + 1) % MAX_SAMPLES as u16;
        self.length -= 1;

        Some(value)
    }

    /// Pushes a two-channel audio sample, making sure not to drop any samples when there is no
    /// space in the queue
    fn push_sample(&mut self, left: u8, right: u8) -> bool {
        if let Some(skipped_right) = self.skipped_right {
            if self.push(skipped_right) {
                self.skipped_right = None;
            } else {
                return false;
            }
        }

        if !self.push(left) {
            return false;
        }

        // The left channel is queued, so hold on to the right one until there is room
        if !self.push(right) {
            self.skipped_right = Some(right);
        }

        true
    }

    pub fn play(&mut self, samples: &[u8], left_volume: u8, right_volue: u8) -> usize {
        for (i, &sample) in samples.iter().enumerate() {
            let (left, right) = split_sample(sample, left_volume, right_volue);
            if !self.push_sample(left, right) {
                return i;
            }
        }

        samples.len()
    }
}

unsafe impl Send for SampleQueue {}
unsafe impl Sync for SampleQueue {}

impl AudioCallback for SampleQueue {
    type Channel = u8;

    fn callback(&mut self, out: &mut [Self::Channel]) {
        for out_sample in out.iter_mut() {
            *out_sample = self.pop().unwrap_or(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_queue_keeps_the_right_channel_for_later() {
        let mut queue = SampleQueue::new();
        for _ in 0..MAX_SAMPLES - 1 {
            assert!(queue.push(0));
        }

        assert!(queue.push_sample(1, 2));
        assert!(!queue.push_sample(3, 4));

        for _ in 0..MAX_SAMPLES {
            queue.pop();
        }
        assert!(queue.push_sample(3, 4));
        assert_eq!([queue.pop(), queue.pop(), queue.pop()], [Some(2), Some(3), Some(4)]);
    }
}
