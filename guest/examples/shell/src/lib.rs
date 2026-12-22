//! The basic text shell that computers start with.
//!
//! - `NAME=value` sets an environment variable to the rest of the line
//! - `program arguments...` runs a program from one of [PROGRAM_DIRS]
//! - `echo words...` prints its arguments
//! - `$NAME` is replaced with that variable in any of the above

use std::sync::atomic::{AtomicI32, AtomicU8, AtomicUsize, Ordering::Relaxed};

use screen::{SCREEN_AREA, SCREEN_HEIGHT, SCREEN_WIDTH};
use wasm_os::fs;

const COLUMNS: usize = SCREEN_WIDTH / 8;
const ROWS: usize = SCREEN_HEIGHT / 8;

const BACKGROUND: u8 = 0;
const FOREGROUND: u8 = 0b111_111_11;

const PROMPT: &[u8] = b"> ";
const PROGRAM_DIRS: [&str; 4] = ["", "bin/", "rom/bin/", "bios/bin/"];

/// Collects what programs print, because files are the only place that output can be redirected.
// shortcut: output only appears once a program ends, use a byte queue when the kernel has them
const OUTPUT_FILE: &str = "/.shell_output";

const ENTER: u8 = b'\r';
const BACKSPACE: u8 = 8;

// Event handlers can interrupt `run` at any point, even inside of the allocator. They must not
// allocate, and only share these atomics with it.

/// A ring buffer of typed characters, including [ENTER] and [BACKSPACE].
static TYPED: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];
static TYPED_END: AtomicUsize = AtomicUsize::new(0);
static TYPED_START: AtomicUsize = AtomicUsize::new(0);

/// The running program, which receives all input. 0 when there is none.
static CHILD: AtomicI32 = AtomicI32::new(0);
static EXITED_CHILD: AtomicI32 = AtomicI32::new(0);
static EXIT_CODE: AtomicI32 = AtomicI32::new(0);

fn push_typed(character: u8) {
    let end = TYPED_END.load(Relaxed);
    if end - TYPED_START.load(Relaxed) < TYPED.len() {
        TYPED[end % TYPED.len()].store(character, Relaxed);
        TYPED_END.store(end + 1, Relaxed);
    }
}

fn pop_typed() -> Option<u8> {
    let start = TYPED_START.load(Relaxed);
    if start == TYPED_END.load(Relaxed) {
        return None;
    }
    let character = TYPED[start % TYPED.len()].load(Relaxed);
    TYPED_START.store(start + 1, Relaxed);
    Some(character)
}

/// Passes the current event to the running program. Returns false if there is none.
fn forward_event() -> bool {
    let child = CHILD.load(Relaxed);
    if child != 0 {
        wasm_os::resend_event(child);
    }
    child != 0
}

extern "C" fn on_other_event(_: i32) {
    forward_event();
}

extern "C" fn on_char(_: i32) {
    if forward_event() {
        return;
    }
    let mut character = [0; 4];
    wasm_os::get_event_data(&mut character);
    // The font only has ASCII characters
    if let Ok(character @ b' '..=b'~') = u8::try_from(u32::from_le_bytes(character)) {
        push_typed(character);
    }
}

extern "C" fn on_key_down(_: i32) {
    if forward_event() {
        return;
    }
    let mut key = [0];
    wasm_os::get_event_data(&mut key);
    if let [ENTER | BACKSPACE] = key {
        push_typed(key[0]);
    }
}

extern "C" fn on_child_exited(_: i32) {
    let mut code = [0; 4];
    wasm_os::get_event_data(&mut code);
    EXIT_CODE.store(i32::from_le_bytes(code), Relaxed);
    EXITED_CHILD.store(wasm_os::get_event_sender(), Relaxed);
}

fn is_name_character(character: &u8) -> bool {
    character.is_ascii_alphanumeric() || *character == b'_'
}

/// Splits `NAME=value`.
fn parse_assignment(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let equals = line.iter().position(|&c| c == b'=')?;
    let (name, value) = (&line[..equals], &line[equals + 1..]);
    (!name.is_empty() && name.iter().all(is_name_character)).then_some((name, value))
}

/// Replaces each `$NAME` with the variable's value. A `$` without a name is left alone.
fn expand_variables(mut text: &[u8]) -> Vec<u8> {
    let mut expanded = Vec::new();
    while let Some(dollar) = text.iter().position(|&c| c == b'$') {
        expanded.extend_from_slice(&text[..dollar]);
        text = &text[dollar + 1..];

        let end = text.iter().position(|c| !is_name_character(c));
        let (name, rest) = text.split_at(end.unwrap_or(text.len()));
        if name.is_empty() {
            expanded.push(b'$');
        } else {
            expanded.extend(wasm_os::get_var(name));
        }
        text = rest;
    }
    expanded.extend_from_slice(text);
    expanded
}

struct Shell {
    framebuffer: Box<[u8; SCREEN_AREA]>,
    /// What has been printed. Only what fits on the screen is kept.
    lines: Vec<Vec<u8>>,
    input: Vec<u8>,
}

impl Shell {
    fn print(&mut self, text: &[u8]) {
        self.lines.extend(text.split(|&c| c == b'\n').map(<[u8]>::to_vec));
        let hidden = self.lines.len().saturating_sub(ROWS);
        self.lines.drain(..hidden);
    }

    /// Draws everything, with `last_line` underneath.
    fn draw(&mut self, last_line: &[u8]) {
        graphics::clear_draw_region(BACKGROUND);

        let mut rows: Vec<&[u8]> = Vec::new();
        for line in self.lines.iter().map(Vec::as_slice).chain([last_line]) {
            if line.is_empty() {
                rows.push(line);
            }
            rows.extend(line.chunks(COLUMNS));
        }

        let visible = &rows[rows.len().saturating_sub(ROWS)..];
        for (i, row) in visible.iter().enumerate() {
            graphics::draw_text(row, 0, i as i32 * 8, FOREGROUND, BACKGROUND);
        }
        screen::upload_framebuffer(&self.framebuffer);
    }

    fn execute(&mut self, line: &[u8]) {
        let line = line.trim_ascii();
        if let Some((name, value)) = parse_assignment(line) {
            wasm_os::set_var(name, &expand_variables(value));
            return;
        }

        // Split before expanding, so that a variable with spaces is still one argument
        let mut words = line
            .split(|&c| c == b' ')
            .filter(|word| !word.is_empty())
            .map(expand_variables);
        let Some(program) = words.next() else {
            return;
        };
        let args: Vec<Vec<u8>> = words.collect();

        if program == b"echo" {
            self.print(&args.join(&b' '));
        } else {
            self.run_program(&String::from_utf8_lossy(&program), &args);
        }
    }

    fn run_program(&mut self, name: &str, args: &[Vec<u8>]) {
        let mut paths = PROGRAM_DIRS.iter().map(|dir| format!("{dir}{name}.wasm"));
        let Some(path) = paths.find(|path| fs::is_file(path)) else {
            self.print(format!("{name}: not found").as_bytes());
            return;
        };

        let mode = wasm_os::FILE_WRITE | wasm_os::FILE_CREATE | wasm_os::FILE_TRUNCATE;
        let output = fs::open(OUTPUT_FILE, mode);
        let child = wasm_os::spawn(&path, args, output, output);
        if child == 0 {
            fs::close(output);
            self.print(format!("{name}: not a valid program").as_bytes());
            return;
        }

        CHILD.store(child, Relaxed);
        while EXITED_CHILD.load(Relaxed) != child {
            wasm_os::sleep(0.02);
        }
        CHILD.store(0, Relaxed);

        // Writes finish in the background, and seeking waits for them
        fs::seek(output, 0, 0);
        fs::close(output);
        self.print_output();

        let code = EXIT_CODE.load(Relaxed);
        if code != 0 {
            self.print(format!("{name}: exited with code {code}").as_bytes());
        }
    }

    fn print_output(&mut self) {
        let file = fs::open(OUTPUT_FILE, 0);
        if file == 0 {
            return;
        }
        // Keep only what could be visible, since programs may print any amount
        let mut output = Vec::new();
        let mut buffer = [0; 4096];
        while let length @ 1.. = fs::read(file, &mut buffer) {
            output.extend_from_slice(&buffer[..length as usize]);
            let hidden = output.len().saturating_sub(COLUMNS * ROWS);
            output.drain(..hidden);
        }
        fs::close(file);

        if !output.is_empty() {
            self.print(output.strip_suffix(b"\n").unwrap_or(&output));
        }
    }

    fn prompt(&self) -> Vec<u8> {
        [PROMPT, &self.input].concat()
    }
}

#[unsafe(no_mangle)]
fn run() -> i32 {
    let mut shell = Shell {
        framebuffer: vec![BACKGROUND; SCREEN_AREA].try_into().unwrap(),
        lines: vec![b"Blaze-64".to_vec()],
        input: Vec::new(),
    };
    graphics::set_draw_region(
        shell.framebuffer.as_mut_ptr(),
        SCREEN_WIDTH as u32,
        SCREEN_HEIGHT as u32,
    );

    wasm_os::add_event_handler("char", on_char);
    wasm_os::add_event_handler("key_down", on_key_down);
    wasm_os::add_event_handler("child_exited", on_child_exited);
    wasm_os::set_default_handler(on_other_event);

    loop {
        shell.draw(&[&shell.prompt()[..], b"_"].concat());

        let character = loop {
            match pop_typed() {
                Some(character) => break character,
                None => wasm_os::sleep(0.02),
            }
        };
        match character {
            ENTER => {
                let line = shell.prompt();
                shell.print(&line);
                // Shown until the program draws something itself
                shell.draw(b"");
                let input = std::mem::take(&mut shell.input);
                shell.execute(&input);
            }
            BACKSPACE => {
                shell.input.pop();
            }
            _ => shell.input.push(character),
        }
    }
}
