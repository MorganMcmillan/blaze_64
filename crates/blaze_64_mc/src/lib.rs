//! C interface used by the Minecraft mod (`Native.java`).
//!
//! Java polls a [Computer] once per tick; Rust never calls into Java. The kernels themselves are
//! not thread-safe, so all of them run on one thread and only share [State] with Java.

mod drivers;

use std::{
    collections::VecDeque,
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Duration,
};

use blaze_64::{cell::mut_cell::MutCell, kernel::Kernel};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

pub const SCREEN_SIZE: usize = 384 * 216;
/// The same amount of sound that `blaze_64_pc` buffers.
const MAX_AUDIO_SAMPLES: usize = 16384;
const MAX_QUEUED_EVENTS: usize = 1024;

struct State {
    framebuffer: Box<[u8]>,
    /// Changes whenever the framebuffer does.
    screen_version: u32,
    mouse: (u16, u16),
    /// Signal strengths, 4 bits per side.
    redstone_input: u32,
    redstone_output: u32,
    /// Mono samples, where 0 is silence.
    audio: VecDeque<u8>,
    events: Vec<(String, Vec<u8>)>,
}

impl State {
    fn push_event(&mut self, name: String, data: Vec<u8>) {
        if self.events.len() < MAX_QUEUED_EVENTS {
            self.events.push((name, data));
        }
    }
}

pub struct Computer {
    state: Mutex<State>,
    running: AtomicBool,
    stopping: AtomicBool,
}

impl Computer {
    fn new() -> Self {
        Self {
            state: Mutex::new(State {
                framebuffer: vec![0; SCREEN_SIZE].into(),
                screen_version: 1,
                mouse: (0, 0),
                redstone_input: 0,
                redstone_output: 0,
                audio: VecDeque::new(),
                events: Vec::new(),
            }),
            running: AtomicBool::new(true),
            stopping: AtomicBool::new(false),
        }
    }

    /// Never hold this across an await, or while touching wasm memory (which can panic).
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }
}

// shortcut: every computer shares one thread, so a slow one delays the rest. Use a pool of these
// threads when servers run many busy computers.
static COMPUTER_THREAD: LazyLock<UnboundedSender<(PathBuf, Arc<Computer>)>> = LazyLock::new(|| {
    let (sender, mut receiver) = unbounded_channel::<(PathBuf, Arc<Computer>)>();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        // Programs run for up to 5ms at a time, so check timers after each instead of every 61
        .event_interval(1)
        .build()
        .unwrap();

    std::thread::Builder::new()
        .name("blaze-64".into())
        .spawn(move || {
            runtime.block_on(async move {
                while let Some((root_dir, computer)) = receiver.recv().await {
                    tokio::spawn(async move {
                        // A separate task, so that a panic still marks the computer as off
                        let _ = tokio::spawn(run_computer(root_dir, computer.clone())).await;
                        computer.running.store(false, Relaxed);
                    });
                }
            })
        })
        .unwrap();

    sender
});

async fn run_computer(root_dir: PathBuf, computer: Arc<Computer>) {
    // Processes point back to the kernel, so it can't be kept in a `Box`, which must be unaliased
    let kernel: &'static MutCell<Kernel<()>> = Box::leak(Box::new(MutCell::new(Kernel::new(
        &root_dir,
        drivers::all(&computer),
    ))));

    run_kernel(kernel, &root_dir, &computer).await;

    Kernel::stop(kernel).await;
    // SAFETY: it was leaked above, and every process that used it has ended
    drop(unsafe { Box::from_raw(std::ptr::from_ref(kernel).cast_mut()) });
}

async fn run_kernel(kernel: &'static MutCell<Kernel<()>>, root_dir: &Path, computer: &Computer) {
    if let Err(e) = Kernel::run_boot(kernel).await {
        eprintln!("Could not boot computer {}: {e:?}", root_dir.display());
        return;
    }

    while !computer.stopping.load(Relaxed) && !kernel.root_exited() {
        let events = std::mem::take(&mut computer.state().events);
        for (name, data) in events {
            kernel.borrow_static().send_event_to_root(&name, &data);
        }
        Kernel::update(kernel, &mut ());
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// # Safety
/// `ptr` must be valid for reading `len` bytes.
unsafe fn bytes<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    unsafe { std::slice::from_raw_parts(ptr, len) }
}

// In every function below, `computer` must come from `blaze_start` and not have been stopped, and
// buffers must be valid for the given length.

/// Boots a computer whose files are in the existing directory `path`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_start(path: *const u8, path_len: usize) -> *const Computer {
    let path = Path::new(OsStr::from_bytes(unsafe { bytes(path, path_len) }));
    let computer = Arc::new(Computer::new());
    if COMPUTER_THREAD
        .send((path.to_owned(), computer.clone()))
        .is_err()
    {
        computer.running.store(false, Relaxed);
    }
    Arc::into_raw(computer)
}

/// Shuts the computer down in the background and frees the handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_stop(computer: *const Computer) {
    unsafe { Arc::from_raw(computer) }
        .stopping
        .store(true, Relaxed);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_is_running(computer: &Computer) -> bool {
    computer.running.load(Relaxed)
}

/// Queues an event for the root process. Events are dropped when too many are waiting.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_send_event(
    computer: &Computer,
    name: *const u8,
    name_len: usize,
    data: *const u8,
    data_len: usize,
) {
    let (name, data) = unsafe { (bytes(name, name_len), bytes(data, data_len)) };
    let name = String::from_utf8_lossy(name).into_owned();
    computer.state().push_event(name, data.to_owned());
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_set_mouse(computer: &Computer, x: u16, y: u16) {
    computer.state().mouse = (x, y);
}

/// Copies the screen to `out` ([SCREEN_SIZE] bytes) unless it is still at `last_version`.
/// Returns the current version, which is never 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_read_screen(
    computer: &Computer,
    out: *mut u8,
    last_version: u32,
) -> u32 {
    let state = computer.state();
    if state.screen_version != last_version {
        unsafe { out.copy_from_nonoverlapping(state.framebuffer.as_ptr(), SCREEN_SIZE) };
    }
    state.screen_version
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_set_redstone_input(computer: &Computer, levels: u32) {
    let mut state = computer.state();
    if state.redstone_input != levels {
        state.redstone_input = levels;
        state.push_event("redstone".into(), Vec::new());
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_redstone_output(computer: &Computer) -> u32 {
    computer.state().redstone_output
}

/// Moves up to `capacity` samples to `out` as unsigned 8-bit mono 44.1kHz audio.
/// Returns how many were written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn blaze_read_audio(
    computer: &Computer,
    out: *mut u8,
    capacity: usize,
) -> usize {
    let mut state = computer.state();
    let count = capacity.min(state.audio.len());
    for (i, sample) in state.audio.drain(..count).enumerate() {
        // Programs rest at 0 but unsigned audio rests at 128. Using only the upper half avoids a
        // pop whenever a sound starts or ends.
        unsafe { out.add(i).write(128 + sample / 2) };
    }
    count
}

#[cfg(test)]
mod tests;
