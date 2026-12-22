# Blaze-64: Fast, Simple computers

Blaze-64 is a fantasy computer that runs on Webassembly and allows users to quickly write their own programs. It comes with an event system, graphics library, and other things you would typically find in an operating system.

## Embedding Blaze-64

Blaze-64 is designed to be embedded into your game as a mod. Players can use it to automate tasks or express their creativity.

Functionality is exposed to Blaze-64 through the `Driver` trait. Drivers expose functions inside `register_functions`. 

Example of a logger driver:

```rust
let name = self.name();

linker.func_wrap(name, "log_message", move |ctx: ProcessContext<T>, msg_ptr: i32, msg_len: u32| {
    let message = system_functions::get_memory(&ctx, msg_ptr, msg_len);

    ctx.data().kernel.get_driver::<Logger>(id).log(message);
})?;
```

## Shell

`guest/examples/shell` is the program that Minecraft computers start with. Run it on a PC with `guest/examples/run.sh shell`.

- `program arguments...` runs `program.wasm` from the current folder, `bin`, `rom/bin` or `bios/bin`. Its output is shown once it ends. While it runs, it receives all input.
- `NAME=value` sets an environment variable, and `$NAME` is replaced with its value. Programs inherit these variables.
- `echo words...` prints its arguments.
- `play file.wav` plays an 8-bit, 44100 Hz WAV file, and Q stops it. Stereo is mixed down to mono. Convert other files with `ffmpeg -i song.mp3 -ar 44100 -c:a pcm_u8 song.wav`.

## Minecraft

`minecraft/` is a Fabric mod for Minecraft 26.3 that adds a computer block. Computers run on the server, which must be Linux x86_64.

- Build: `cd minecraft && ./gradlew build` (needs Java 25, and Rust with the `wasm32-unknown-unknown` target). The mod is written to `build/libs/`.
- Try it: `./gradlew runClient`
- Test it in a real client: `./gradlew runClientGameTest`

Each computer keeps its files in `<world>/blaze_64/<number>/`, and its number is shown above its screen. Put your program there as `boot.wasm`, then press Ctrl+R on the computer to restart it. Without one it runs the shell.

Programs written for `blaze_64_pc` also work here. The additional `redstone` driver library reads and sets redstone signals.
