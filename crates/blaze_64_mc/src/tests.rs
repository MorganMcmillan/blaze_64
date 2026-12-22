use super::*;
use std::time::Instant;

/// `run` sleeps forever, so every handler here runs while it is suspended.
const EVENTS: &str = r#"(module
  (import "env" "sleep" (func $sleep (param f64)))
  (import "env" "add_event_handler" (func $on (param i32 i32 i32) (result i32)))
  (import "env" "get_event_data" (func $data (param i32 i32)))
  (import "driver_screen" "upload_framebuffer" (func $upload (param i32)))
  (import "driver_input" "get_mouse_x" (func $mouse_x (result i32)))
  (import "driver_audio" "play_sound" (func $play (param i32 i32 i32 i32) (result i32)))
  (import "driver_redstone" "get_input" (func $get (param i32) (result i32)))
  (import "driver_redstone" "set_output" (func $set (param i32 i32)))
  (memory (export "memory") 3)
  (table (export "__indirect_function_table") 2 funcref)
  (elem (i32.const 0) $key $redstone)
  (data (i32.const 0) "key_downredstone")
  (func $key (param i32)
    (call $data (i32.const 1024) (i32.const 1))
    (i32.store8 (i32.const 1025) (call $mouse_x))
    (call $upload (i32.const 1024))
    (drop (call $play (i32.const 1024) (i32.const 1) (i32.const 255) (i32.const 255))))
  (func $redstone (param i32)
    (call $set (i32.const 2) (call $get (i32.const 3))))
  (func (export "run") (result i32)
    (drop (call $on (i32.const 0) (i32.const 8) (i32.const 0)))
    (drop (call $on (i32.const 8) (i32.const 8) (i32.const 1)))
    (call $set (i32.const 0) (i32.const 1))
    (loop (call $sleep (f64.const 0.01)) (br 0))
    unreachable))"#;

const SPIN: &str = r#"(module (memory (export "memory") 1)
  (func (export "run") (result i32) (loop (br 0)) unreachable))"#;

const OUT_OF_BOUNDS_UPLOAD: &str = r#"(module
  (import "driver_screen" "upload_framebuffer" (func $upload (param i32)))
  (memory (export "memory") 1)
  (func (export "run") (result i32) (call $upload (i32.const 0)) (i32.const 0)))"#;

const EXIT: &str = r#"(module (memory (export "memory") 1)
  (func (export "run") (result i32) (i32.const 0)))"#;

const EXIT_CALL: &str = r#"(module (import "env" "exit" (func $exit (param i32)))
  (memory (export "memory") 1)
  (func (export "run") (result i32) (call $exit (i32.const 3)) (loop (br 0)) unreachable))"#;

/// Calls `exit` from an event handler while `run` is suspended.
const EXIT_IN_HANDLER: &str = r#"(module (import "env" "exit" (func $exit (param i32)))
  (import "env" "sleep" (func $sleep (param f64)))
  (import "env" "add_event_handler" (func $on (param i32 i32 i32) (result i32)))
  (memory (export "memory") 1)
  (table (export "__indirect_function_table") 1 funcref)
  (elem (i32.const 0) $handler)
  (data (i32.const 0) "redstone")
  (func $handler (param i32) (call $exit (i32.const 3)))
  (func (export "run") (result i32)
    (drop (call $on (i32.const 0) (i32.const 8) (i32.const 0)))
    (loop (call $sleep (f64.const 0.01)) (br 0))
    unreachable))"#;

const NO_RUN_FUNCTION: &str = r#"(module (memory (export "memory") 1))"#;

/// Sets the top output once 40 children are running.
const SPAWNER: &str = r#"(module
  (import "env" "sleep" (func $sleep (param f64)))
  (import "env" "spawn"
    (func $spawn (param i32 i32 i32 i32 i32 i32 i32 i32) (result i32)))
  (import "driver_redstone" "set_output" (func $set (param i32 i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "child.wasm")
  (func (export "run") (result i32) (local $i i32)
    (loop $next
      (if (i32.eqz (call $spawn (i32.const 0) (i32.const 10) (i32.const 0) (i32.const 0)
          (i32.const 0) (i32.const 1) (i32.const 2) (i32.const 3))) (then unreachable))
      (call $sleep (f64.const 0.002))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br_if $next (i32.lt_u (local.get $i) (i32.const 40))))
    (call $set (i32.const 1) (i32.const 1))
    (loop (call $sleep (f64.const 0.01)) (br 0))
    unreachable))"#;

fn start(name: &str, program: &str) -> &'static Computer {
    let dir = std::env::temp_dir().join(format!("blaze_64_mc_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // wasmtime accepts the text format, so no compiled fixture is needed
    std::fs::write(dir.join("boot.wasm"), program).unwrap();
    std::fs::write(dir.join("child.wasm"), EVENTS).unwrap();
    let path = dir.as_os_str().as_bytes();
    unsafe { &*blaze_start(path.as_ptr(), path.len()) }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let start = Instant::now();
    while !condition() {
        assert!(start.elapsed() < Duration::from_secs(20), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Stops the computer, keeping it alive long enough to see that it did.
fn stop(computer: &'static Computer) {
    unsafe {
        Arc::increment_strong_count(computer);
        blaze_stop(computer);
        wait_until("stop", || !blaze_is_running(computer));
        drop(Arc::from_raw(computer));
    }
}

#[test]
fn drivers_and_events_work_while_run_is_suspended() {
    let computer = start("events", EVENTS);
    unsafe {
        wait_until("boot", || blaze_redstone_output(computer) == 1);

        let mut screen = vec![9; SCREEN_SIZE];
        let version = blaze_read_screen(computer, screen.as_mut_ptr(), 0);
        assert!(screen.iter().all(|&pixel| pixel == 0));

        blaze_set_mouse(computer, 200, 0);
        blaze_send_event(computer, b"key_down".as_ptr(), 8, [100, 0].as_ptr(), 2);
        wait_until("key event", || computer.state().screen_version != version);
        blaze_read_screen(computer, screen.as_mut_ptr(), version);
        assert_eq!(screen[..3], [100, 200, 0]);

        let mut audio = [0; 8];
        wait_until("audio", || !computer.state().audio.is_empty());
        assert_eq!(blaze_read_audio(computer, audio.as_mut_ptr(), 8), 1);
        assert_eq!(audio[0], 128 + 50);

        blaze_set_redstone_input(computer, 12 << 12);
        wait_until("redstone", || blaze_redstone_output(computer) == 12 << 8 | 1);

        assert!(blaze_is_running(computer));
    }
    stop(computer);
}

#[test]
fn a_busy_program_blocks_neither_other_computers_nor_stopping() {
    let busy = start("spin", SPIN);
    let computer = start("beside_spin", EVENTS);
    wait_until("boot", || computer.state().redstone_output == 1);
    stop(busy);
    stop(computer);
}

#[test]
fn many_processes_can_run_at_once() {
    let computer = start("spawner", SPAWNER);
    wait_until("spawning", || computer.state().redstone_output >> 4 == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert!(computer.running.load(Relaxed));
    stop(computer);
}

#[test]
fn finished_crashed_and_missing_programs_turn_off() {
    for (name, program) in [
        ("exit", EXIT),
        ("exit_call", EXIT_CALL),
        ("exit_in_handler", EXIT_IN_HANDLER),
        ("no_run", NO_RUN_FUNCTION),
        ("crash", OUT_OF_BOUNDS_UPLOAD),
        ("invalid", "not wasm"),
    ] {
        let computer = start(name, program);
        let mut level = 0;
        wait_until(name, || {
            // Repeated because the handler may not have been added yet
            level = (level + 1) % 16;
            unsafe { blaze_set_redstone_input(computer, level) };
            !computer.running.load(Relaxed)
        });
        unsafe { blaze_stop(computer) };
    }
}
