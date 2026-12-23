use std::{
    any::Any,
    collections::{HashMap, hash_map::Entry},
    io,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::Arc,
    time::Duration,
};

use string_interner::{StringInterner, backend::StringBackend, symbol::SymbolU32};
use tokio::task;
use wasmtime::{Caller, Config, Engine};

use crate::{
    async_file::AsyncFile,
    cell::mut_cell::MutCell,
    driver::Driver,
    event::Event,
    filesystem::Filesystem,
    id::{Id, IdStore},
    process::Process,
    wasm_process::WasmProcess,
};

pub type Pid = Id;
pub type ProcessLinker<T> = wasmtime::Linker<Process<T>>;
pub type ProcessContext<'a, T> = Caller<'a, Process<T>>;

pub const ROOT_PID: Pid = Id::new(1);

#[derive(Debug)]
pub enum CreateProcessError {
    FileNotFound,
    InvalidWasm,
    IncorrectFileType,
    Other,
}

impl From<io::Error> for CreateProcessError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::FileNotFound,
            _ => Self::Other,
        }
    }
}

/// A kernel is the central construct of Blaze-64.
/// It represents an instance of a Blaze-64 computer.
pub struct Kernel<T: 'static> {
    engine: Engine,
    pub drivers: Vec<Box<dyn Driver<T>>>,
    // A sparse map of Pids to processes. Boxed so that running processes never move in memory
    pub processes: IdStore<Box<WasmProcess<T>>>,
    // Processes still waiting for their driver states, which need `userdata` from `update`
    pending_driver_states: Vec<Pid>,
    // A map of process names to Pids
    process_names: HashMap<Box<str>, Pid>,
    current_event: Option<NonNull<Event>>,
    interned_event_names: StringInterner<StringBackend>,
    /// The files that programs can access, and are executed from
    pub filesystem: Filesystem,
}

unsafe impl<T> Send for Kernel<T> {}
unsafe impl<T> Sync for Kernel<T> {}

const BIOS_BOOT_PROCESS: &str = "bios/boot.wasm";
const ROM_BOOT_PROCESS: &str = "rom/boot.wasm";
const USER_BOOT_PROCESS: &str = "boot.wasm";

fn create_system_folders(filesystem: &Filesystem) {
    // TODO: replace with actually placing files inside these directories, when I figure out how to
    // do that
    let _ = filesystem.create_directory("bios");
    let _ = filesystem.create_directory("bios/bin");
    let _ = filesystem.create_directory("bios/lib");
}

impl<T: 'static> Kernel<T> {
    /// Creates a new instance mounted to `root_dir` and with `drivers` loaded.
    /// Note that this on its own doesn't do anything. You'll need to call `run_boot` to actually
    /// start up the computer.
    pub fn new(root_dir: &Path, drivers: Vec<Box<dyn Driver<T>>>) -> Self {
        let mut config = Config::new();
        config.strategy(wasmtime::Strategy::Cranelift);
        config.epoch_interruption(true);

        let engine = Engine::new(&config).unwrap();
        let engine_clone = engine.weak();

        // Create a thread to periodically preempt running processes
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(5));
                if let Some(engine) = engine_clone.upgrade() {
                    engine.increment_epoch();
                } else {
                    break;
                }
            }
        });

        let filesystem = Filesystem::new(root_dir).unwrap();
        create_system_folders(&filesystem);

        Self {
            engine,
            drivers,
            processes: IdStore::new(),
            pending_driver_states: Vec::new(),
            process_names: HashMap::new(),
            current_event: None,
            interned_event_names: StringInterner::new(),
            filesystem,
        }
    }

    /// Checks if the `boot.wasm` process exited or crashed
    pub fn root_exited(&self) -> bool {
        self.get_process(ROOT_PID).is_none_or(|root| {
            let join_handle = &root.store.data().join_handle;
            join_handle.as_ref().is_some_and(|handle| handle.is_finished())
        })
    }

    /// Ends every process, after which the kernel can be dropped.
    /// Must be called from the same single-threaded runtime that runs the processes.
    pub async fn stop(kernel: &'static MutCell<Kernel<T>>) {
        for process in kernel.borrow_static().processes.iter_mut() {
            if let Some(handle) = &mut process.store.data_mut().join_handle {
                handle.abort();
                let _ = handle.await;
            }
        }
    }

    /// Runs the file `boot.wasm` in either `/bios`, `/rom`, or the root directory.
    /// This is to allow users and distrubutors to have full control over their computers.
    pub async fn run_boot(
        kernel: &'static MutCell<Kernel<T>>,
    ) -> Result<(), CreateProcessError> {
        let root_pid = Kernel::create_boot_process(kernel).await?;
        let root = kernel.borrow_static().get_process_mut(root_pid).unwrap();
        let join_handle = task::spawn(root.run());

        kernel
            .borrow_static()
            .get_process_mut(root_pid)
            .unwrap()
            .store
            .data_mut()
            .set_join_handle(join_handle);

        Ok(())
    }

    async fn create_boot_process(
        kernel: &'static MutCell<Kernel<T>>,
    ) -> Result<Pid, CreateProcessError> {
        async fn create_boot_process<T>(
            kernel: &'static MutCell<Kernel<T>>,
            path: &str,
        ) -> Result<Pid, CreateProcessError> {
            Kernel::create_process(
                kernel,
                path,
                Pid::default(),
                Box::new([]),
                Arc::new(MutCell::new(AsyncFile::stdin())),
                Arc::new(MutCell::new(AsyncFile::stdout())),
                Arc::new(MutCell::new(AsyncFile::stderr())),
            )
            .await
        }

        match create_boot_process(kernel, USER_BOOT_PROCESS).await {
            Err(CreateProcessError::FileNotFound) => {
                match create_boot_process(kernel, ROM_BOOT_PROCESS).await {
                    Err(CreateProcessError::FileNotFound) => {
                        create_boot_process(kernel, BIOS_BOOT_PROCESS).await
                    }
                    result => result,
                }
            }
            result => result,
        }
    }

    /// Executes a new wasm process.
    pub async fn run_process(
        kernel: &'static MutCell<Kernel<T>>,
        path: &str,
        parent: Pid,
        args: Box<[Box<[u8]>]>,
        stdin: Arc<MutCell<AsyncFile>>,
        stdout: Arc<MutCell<AsyncFile>>,
        stderr: Arc<MutCell<AsyncFile>>,
    ) -> Result<Pid, CreateProcessError> {
        let pid = Kernel::create_process(kernel, path, parent, args, stdin, stdout, stderr).await?;
        let process = kernel.borrow_static().get_process_mut(pid).unwrap();
        let join_handle = task::spawn(process.run());

        kernel
            .borrow_static()
            .get_process_mut(pid)
            .unwrap()
            .store
            .data_mut()
            .set_join_handle(join_handle);

        println!("Spawned process '{path}'");

        Ok(pid)
    }

    pub async fn create_process(
        kernel: &'static MutCell<Kernel<T>>,
        path: &str,
        parent: Pid,
        args: Box<[Box<[u8]>]>,
        stdin: Arc<MutCell<AsyncFile>>,
        stdout: Arc<MutCell<AsyncFile>>,
        stderr: Arc<MutCell<AsyncFile>>,
    ) -> Result<Pid, CreateProcessError> {
        if !path.ends_with(".wasm") {
            return Err(CreateProcessError::IncorrectFileType);
        }

        let binary = kernel.filesystem.read(path)?;
        let path = std::path::Path::new(path);
        let label = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("_UNKNOWN_PROGRAM");

        let cwd = if parent.index() == 0 {
            PathBuf::new()
        } else {
            kernel
                .get_process(parent)
                .unwrap()
                .store
                .data()
                .current_working_directory
                .clone()
        };

        let environment = if parent.index() == 0 {
            HashMap::new()
        } else {
            kernel
                .get_process(parent)
                .unwrap()
                .store
                .data()
                .environment
                .clone()
        };

        let process = Process::new(
            kernel,
            parent,
            args,
            environment,
            label,
            cwd,
            stdin,
            stdout,
            stderr,
        );

        let wasm_process = match WasmProcess::new(kernel, binary, &kernel.engine, process).await {
            Ok(w) => w,
            Err(e) => {
                eprintln!("Wasm error: {:?}", e);
                return Err(CreateProcessError::InvalidWasm);
            }
        };

        let pid = kernel.borrow_static().processes.new_id(Box::new(wasm_process));

        kernel
            .borrow_static()
            .get_process_mut(pid)
            .unwrap()
            .store
            .data_mut()
            .set_pid(pid);
        kernel.borrow_static().pending_driver_states.push(pid);

        // If not root process:
        if parent.index() != 0 {
            kernel
                .borrow_static()
                .get_process_mut(parent)
                .expect("Expected a parent process to exist.")
                .store
                .data_mut()
                .add_child(pid);
        }

        Ok(pid)
    }

    pub fn delete_process(&mut self, pid: Pid) {
        self.processes.delete_id(pid);
    }

    pub fn get_process(&self, pid: Pid) -> Option<&WasmProcess<T>> {
        self.processes.data(pid).map(Box::as_ref)
    }

    pub fn get_process_mut(&mut self, pid: Pid) -> Option<&mut WasmProcess<T>> {
        self.processes.data_mut(pid).map(Box::as_mut)
    }

    pub fn update(kernel: &'static MutCell<Self>, userdata: &mut T) {
        Self::create_pending_driver_states(kernel, userdata);
        for driver in kernel.borrow_static().drivers.iter_mut() {
            driver.update(kernel, userdata);
        }
    }

    fn create_pending_driver_states(kernel: &'static MutCell<Self>, userdata: &mut T) {
        for pid in std::mem::take(&mut kernel.borrow_static().pending_driver_states) {
            // The process may have been deleted since it was queued
            let Some(process) = kernel.borrow_static().get_process_mut(pid) else {
                continue;
            };
            let process = process.store.data_mut();
            for (id, driver) in kernel.borrow_static().drivers.iter_mut().enumerate() {
                // A reused pid can be queued twice
                if process.driver_states.contains_key(&id) {
                    continue;
                }
                if let Some(state) = driver.create_process_state(kernel, userdata) {
                    process.add_driver_state(id, state);
                }
            }
        }
    }

    // Drivers

    /// Accesses the given driver by its name.
    /// Currently this just iterates over all drivers, but in the future a
    /// `HashMap<&'static str, usize> may be used.
    fn get_driver_by_name(&mut self, name: &str) -> Option<(usize, &mut dyn Driver<T>)> {
        for (id, driver) in self.drivers.iter_mut().enumerate() {
            if driver.name() == name {
                return Some((id, driver.as_mut()));
            }
        }
        None
    }

    /// Loads each driver's functions.
    pub fn load_driver_functions(
        &mut self,
        linker: &mut ProcessLinker<T>,
        imported_modules: &[&str],
    ) -> wasmtime::Result<()> {
        for driver_name in imported_modules.iter().copied() {
            if let Some((id, driver)) = self.get_driver_by_name(driver_name) {
                driver.register_functions(linker, id)?;
            }
        }

        Ok(())
    }

    /// Gets the given driver by its id, casting it to its concrete type.
    ///
    /// # Panics
    ///
    /// Panics if the driver's id does not belong to this driver.
    pub fn get_driver<D: Any>(&mut self, id: usize) -> &mut D {
        self.drivers[id].as_any().downcast_mut().unwrap()
    }

    // Events

    /// Interns an event's name.
    /// Interned event names are used to make handler lookups faster.
    pub fn intern_event_name(&mut self, name: &str) -> SymbolU32 {
        self.interned_event_names.get_or_intern(name)
    }

    /// Sends the given event to the program.
    /// Event data is copied to the event itself, so programs can manipulate the address without
    /// affecting the event's data.
    pub fn send_event(
        &mut self,
        event_name: &str,
        event_data: &[u8],
        sender: Pid,
        receiver: Pid,
    ) -> i32 {
        let interned_name = self.interned_event_names.get_or_intern(event_name);
        let copied_data = event_data.to_owned().into_boxed_slice();

        let event = Event::new(copied_data, sender, interned_name);

        if let Some(receiver_process) = self.get_process_mut(receiver) {
            receiver_process.store.data_mut().push_event(event);
            0
        } else {
            -1
        }
    }

    /// Sends an event to the root process.
    /// Meant to be used by input drivers, where the root process can then call [resend_event] to
    /// pass input to its children.
    pub fn send_event_to_root(&mut self, event_name: &str, event_data: &[u8]) -> i32 {
        self.send_event(event_name, event_data, Id::default(), ROOT_PID)
    }

    /// Re-sends an event to the program.
    /// Event data is reference counted, meaning events can be efficiently passed around to other programs.
    pub fn resend_event(&mut self, event: &Event, sender: Pid, receiver: Pid) -> i32 {
        if let Some(receiver_process) = self.get_process_mut(receiver) {
            let event = Event::from_resent(event, sender);
            receiver_process.store.data_mut().push_event(event);
            0
        } else {
            -1
        }
    }

    /// Sets the currently handled event.
    pub fn set_current_event(&mut self, event_ptr: *mut Event) {
        self.current_event = NonNull::new(event_ptr);
    }

    /// Unsets the currently handled event.
    pub fn end_current_event(&mut self) {
        self.current_event = None;
    }

    /// Gets the currently handled event.
    /// This is used to allow programs to access the event's data.
    pub fn get_current_event(&self) -> Option<&Event> {
        // SAFETY: the pointer is cleared as soon as the event's handler returns
        self.current_event.map(|event| unsafe { event.as_ref() })
    }

    /// Gets the currently handled event's name.
    pub fn get_event_name(&self, interned_name: SymbolU32) -> &str {
        self.interned_event_names
            .resolve(interned_name)
            .unwrap_or("NO_EVENT_NAME")
    }

    // Proceses

    /// Sets the lookup name of the process `Pid`.
    pub fn set_process_name(&mut self, pid: Pid, name: &str) -> bool {
        match self.process_names.entry(name.into()) {
            Entry::Vacant(entry) => {
                entry.insert(pid);
                true
            }
            Entry::Occupied(_) => false,
        }
    }

    pub fn get_pid_by_name(&self, name: &str) -> Pid {
        self.process_names
            .get(name)
            .copied()
            .unwrap_or_else(Pid::default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StateDriver;

    impl Driver<u32> for StateDriver {
        fn name(&self) -> &'static str {
            "driver_state"
        }

        fn register_functions(&self, _: &mut ProcessLinker<u32>, _: usize) -> wasmtime::Result<()> {
            Ok(())
        }

        fn update(&mut self, _: &'static MutCell<Kernel<u32>>, _: &mut u32) {}

        fn create_process_state(
            &mut self,
            _: &'static MutCell<Kernel<u32>>,
            created: &mut u32,
        ) -> Option<Box<dyn std::any::Any + Send>> {
            *created += 1;
            Some(Box::new(*created))
        }

        fn as_any(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    #[tokio::test]
    async fn driver_state_is_created_once_on_next_update() {
        let root_dir = std::env::temp_dir().join("blaze_64_driver_state_test");
        std::fs::create_dir_all(&root_dir).unwrap();
        // wasmtime accepts the text format, so no compiled fixture is needed
        std::fs::write(root_dir.join("empty.wasm"), "(module)").unwrap();

        let kernel: &'static MutCell<Kernel<u32>> = Box::leak(Box::new(MutCell::new(
            Kernel::new(&root_dir, vec![Box::new(StateDriver)]),
        )));
        let null = || Arc::new(MutCell::new(AsyncFile::Null));
        let pid = Kernel::create_process(
            kernel,
            "empty.wasm",
            Pid::default(),
            Box::new([]),
            null(),
            null(),
            null(),
        )
        .await
        .ok()
        .expect("process should be created");
        let state = || {
            let process = kernel.borrow_static().get_process_mut(pid).unwrap();
            process.store.data().get_driver_state::<u32>(0).copied()
        };
        let mut created = 0;

        assert_eq!(state(), None);
        Kernel::update(kernel, &mut created);
        Kernel::update(kernel, &mut created);
        assert_eq!(state(), Some(1));
        assert_eq!(created, 1);
    }

    /// Every path a program passes must be relative to its current directory.
    const PATHS: &str = r#"(module
      (import "env" "create_directory" (func $mkdir (param i32 i32) (result i32)))
      (import "env" "change_directory" (func $cd (param i32 i32) (result i32)))
      (import "env" "write_path" (func $write (param i32 i32 i32 i32) (result i32)))
      (import "env" "file_size" (func $size (param i32 i32) (result i32)))
      (import "env" "file_modified" (func $modified (param i32 i32) (result i64)))
      (import "env" "read_dir" (func $read_dir (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "d")
      (data (i32.const 1) "f")
      (data (i32.const 2) "hello")
      (data (i32.const 7) "/")
      (data (i32.const 8) "/ok")
      (func (export "run") (result i32)
        (drop (call $mkdir (i32.const 0) (i32.const 1)))
        (drop (call $cd (i32.const 0) (i32.const 1)))
        (drop (call $write (i32.const 1) (i32.const 1) (i32.const 2) (i32.const 5)))
        (if (i32.ne (call $size (i32.const 1) (i32.const 1)) (i32.const 5)) (then unreachable))
        (if (i64.lt_s (call $modified (i32.const 1) (i32.const 1)) (i64.const 0))
          (then unreachable))
        (if (i32.eqz (call $read_dir (i32.const 7) (i32.const 1))) (then unreachable))
        (if (call $cd (i32.const 7) (i32.const 1)) (then unreachable))
        (drop (call $write (i32.const 8) (i32.const 3) (i32.const 2) (i32.const 5)))
        (i32.const 0)))"#;

    #[tokio::test]
    async fn program_paths_follow_the_current_directory() {
        let root_dir =
            std::env::temp_dir().join(format!("blaze_64_paths_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root_dir);
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::write(root_dir.join("boot.wasm"), PATHS).unwrap();

        let kernel: &'static MutCell<Kernel<()>> = Box::leak(Box::new(MutCell::new(
            Kernel::new(&root_dir, vec![]),
        )));
        Kernel::run_boot(kernel).await.unwrap();
        tokio::time::timeout(Duration::from_secs(20), async {
            while !kernel.root_exited() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();

        assert_eq!(std::fs::read(root_dir.join("d/f")).unwrap(), b"hello");
        assert!(root_dir.join("ok").is_file(), "a check in the program failed");
    }
}
