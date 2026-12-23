use std::{
    io,
    os::unix::ffi::OsStrExt as _,
    path::PathBuf,
    sync::Arc,
    time::UNIX_EPOCH,
};

use cap_std::time::SystemTime;

use crate::{
    async_file::AsyncFile,
    cell::{mut_cell::MutCell, ptr_cell::PtrCell},
    id::Id,
    kernel::{ProcessContext, ProcessLinker},
    process::Process,
    system_functions::{get_memory, get_str},
};

/// Reads a path out of wasm memory, relative to the program's current directory.
/// Every system function that takes a path must get it from here.
fn get_path<T>(ctx: &ProcessContext<T>, ptr: i32, len: u32) -> Result<PathBuf, i32> {
    Ok(ctx.data().resolve(get_str(ctx, ptr, len)?))
}

fn status<T>(result: io::Result<T>) -> i32 {
    if result.is_ok() { 0 } else { -1 }
}

fn unix_seconds(time: io::Result<SystemTime>) -> i64 {
    time.ok()
        .and_then(|time| time.into_std().duration_since(UNIX_EPOCH).ok())
        .map_or(-1, |duration| duration.as_secs() as i64)
}

pub fn load_system_functions<T>(linker: &mut ProcessLinker<T>) -> wasmtime::Result<()> {
    linker.func_wrap(
        "env",
        "is_directory",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return 0,
            };

            ctx.data().kernel.filesystem.is_directory(path) as i32
        },
    )?;

    linker.func_wrap(
        "env",
        "is_file",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return 0,
            };

            ctx.data().kernel.filesystem.is_file(path) as i32
        },
    )?;

    linker.func_wrap(
        "env",
        "file_exists",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return 0,
            };

            ctx.data().kernel.filesystem.exists(path) as i32
        },
    )?;

    linker.func_wrap(
        "env",
        "file_size",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return -1,
            };

            match ctx.data().kernel.filesystem.size(path) {
                Ok(size) => size as i32,
                Err(_) => -1,
            }
        },
    )?;

    linker.func_wrap(
        "env",
        "file_created",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i64 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return -1,
            };

            unix_seconds(ctx.data().kernel.filesystem.created(path))
        },
    )?;

    linker.func_wrap(
        "env",
        "file_accessed",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i64 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return -1,
            };

            unix_seconds(ctx.data().kernel.filesystem.accessed(path))
        },
    )?;
    linker.func_wrap(
        "env",
        "file_modified",
        |ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i64 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return -1,
            };

            unix_seconds(ctx.data().kernel.filesystem.modified(path))
        },
    )?;

    linker.func_wrap(
        "env",
        "open_file",
        |mut ctx: ProcessContext<T>, path_ptr: i32, path_len: u32, mode: i32| {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(_) => return 0,
            };

            match ctx.data().kernel.filesystem.open(path, mode as u8) {
                Ok(file) => ctx
                    .data_mut()
                    .open_files
                    .new_id(Arc::new(MutCell::new(AsyncFile::File(file))))
                    .as_i32(),
                Err(_) => 0,
            }
        },
    )?;

    linker.func_wrap_async(
        "env",
        "read_file",
        |mut ctx: ProcessContext<T>, (fd, buf_ptr, buf_len): (i32, i32, u32)| {
            Box::new(async move {
                let buf = get_memory(&ctx, buf_ptr, buf_len);

                let Some(file) = ctx.data_mut().get_file(Id::from_i32(fd)) else {
                    return -2;
                };

                match file.borrow_static().read(buf, ctx.data().kernel).await {
                    Ok(bytes) => bytes as i32,
                    Err(_) => -1,
                }
            })
        },
    )?;

    linker.func_wrap_async(
        "env",
        "prepare_file_contents",
        |mut ctx: ProcessContext<T>, (fd,): (i32,)| {
            Box::new(async move {
                let Some(file) = ctx.data_mut().get_file(Id::from_i32(fd)) else {
                    return -2;
                };

                let mut contents = Vec::with_capacity(64);

                if file
                    .borrow_static()
                    .read_to_end(&mut contents, ctx.data().kernel)
                    .await
                    .is_err()
                {
                    return -1;
                };

                ctx.data_mut().prepare_bytes(&contents) as i32
            })
        },
    )?;

    linker.func_wrap_async(
        "env",
        "prepare_path_contents",
        |mut ctx: ProcessContext<T>, (path_ptr, path_len): (i32, u32)| {
            Box::new(async move {
                let path = match get_path(&ctx, path_ptr, path_len) {
                    Ok(p) => p,
                    Err(e) => return e,
                };

                let contents = match ctx.data().kernel.filesystem.read(path) {
                    Ok(c) => c,
                    Err(_) => return -1,
                };

                ctx.data_mut().prepare_bytes(&contents) as i32
            })
        },
    )?;

    linker.func_wrap_async(
        "env",
        "write_file",
        |mut ctx: ProcessContext<T>, (fd, src_ptr, src_len): (i32, i32, u32)| {
            Box::new(async move {
                let src = get_memory(&ctx, src_ptr, src_len);

                let Some(file) = ctx.data_mut().get_file(Id::from_i32(fd)) else {
                    return -2;
                };

                match file.borrow_static().write(src, ctx.data().kernel).await {
                    Ok(bytes) => bytes as i32,
                    Err(_) => -1,
                }
            })
        },
    )?;

    linker.func_wrap_async(
        "env",
        "write_path",
        |mut ctx: ProcessContext<T>,
         (path_ptr, path_len, src_ptr, src_len): (i32, u32, i32, u32)| {
            Box::new(async move {
                let path = match get_path(&ctx, path_ptr, path_len) {
                    Ok(p) => p,
                    Err(e) => return e,
                };

                let src = get_memory(&ctx, src_ptr, src_len);

                status(ctx.data().kernel.filesystem.write(path, src).await)
            })
        },
    )?;

    linker.func_wrap_async(
        "env",
        "seek",
        |mut ctx: ProcessContext<T>, (fd, offset, from): (i32, i32, i32)| {
            Box::new(async move {
                let kernel = ctx.data().kernel;

                let Some(file) = ctx.data_mut().get_file(Id::from_i32(fd)) else {
                    return -2;
                };

                match file
                    .borrow_static()
                    .seek(offset as i64, from as u8, kernel)
                    .await
                {
                    Ok(new_offset) => new_offset as i32,
                    Err(_) => -1,
                }
            })
        },
    )?;

    linker.func_wrap(
        "env",
        "close_file",
        |mut ctx: ProcessContext<T>, fd: i32| -> i32 {
            if ctx.data_mut().open_files.delete_id(Id::from_i32(fd)) {
                0
            } else {
                -1
            }
        },
    )?;

    linker.func_wrap(
        "env",
        "change_directory",
        |mut ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(p) => p,
                Err(e) => return e,
            };

            if !ctx.data().kernel.filesystem.is_directory(&path) {
                return -1;
            }
            ctx.data_mut().current_working_directory = path;
            0
        },
    )?;

    linker.func_wrap(
        "env",
        "move_file",
        |mut ctx: ProcessContext<T>,
         from_ptr: i32,
         from_len: u32,
         to_ptr: i32,
         to_len: u32|
         -> i32 {
            let from = match get_path(&ctx, from_ptr, from_len) {
                Ok(f) => f,
                Err(e) => return e,
            };
            let to = match get_path(&ctx, to_ptr, to_len) {
                Ok(t) => t,
                Err(e) => return e,
            };

            status(ctx.data().kernel.filesystem.rename(from, to))
        },
    )?;

    linker.func_wrap(
        "env",
        "copy_file",
        |mut ctx: ProcessContext<T>,
         from_ptr: i32,
         from_len: u32,
         to_ptr: i32,
         to_len: u32|
         -> i32 {
            let from = match get_path(&ctx, from_ptr, from_len) {
                Ok(f) => f,
                Err(e) => return e,
            };
            let to = match get_path(&ctx, to_ptr, to_len) {
                Ok(t) => t,
                Err(e) => return e,
            };

            status(ctx.data().kernel.filesystem.copy(from, to))
        },
    )?;

    linker.func_wrap(
        "env",
        "delete_file",
        |mut ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(f) => f,
                Err(e) => return e,
            };

            status(ctx.data().kernel.filesystem.remove(path))
        },
    )?;

    linker.func_wrap(
        "env",
        "create_directory",
        |mut ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(f) => f,
                Err(e) => return e,
            };

            status(ctx.data().kernel.filesystem.create_directory(path))
        },
    )?;

    linker.func_wrap(
        "env",
        "read_dir",
        |mut ctx: ProcessContext<T>, path_ptr: i32, path_len: u32| -> i32 {
            let path = match get_path(&ctx, path_ptr, path_len) {
                Ok(f) => f,
                Err(e) => return e,
            };

            match ctx.data().kernel.filesystem.read_directory(path) {
                Ok(entries) => ctx.data_mut().directory_iterators.new_id(entries).as_i32(),
                Err(_) => 0,
            }
        },
    )?;

    linker.func_wrap(
        "env",
        "prepare_dir_entry",
        |mut ctx: ProcessContext<T>, dir_id: i32| -> i32 {
            let mut ctx_cell = PtrCell::new(&mut ctx);
            let dir_id = Id::from_i32(dir_id);
            let Some(dir_iter) = ctx_cell
                .get_mut()
                .data_mut()
                .directory_iterators
                .data_mut(dir_id)
            else {
                return 0;
            };

            fn try_next<T>(
                process: &mut Process<T>,
                dir_iter: &mut cap_std::fs::ReadDir,
                dir_id: Id,
            ) -> i32 {
                match dir_iter.next() {
                    Some(Ok(entry)) => process.prepare_bytes(entry.file_name().as_bytes()) as i32,
                    Some(Err(_)) => try_next(process, dir_iter, dir_id),
                    None => {
                        process.directory_iterators.delete_id(dir_id);
                        0
                    }
                }
            }

            try_next(ctx.data_mut(), dir_iter, dir_id)
        },
    )?;

    linker.func_wrap(
        "env",
        "close_dir",
        |mut ctx: ProcessContext<T>, dir_id: i32| {
            ctx.data_mut()
                .directory_iterators
                .delete_id(Id::from_i32(dir_id));
        },
    )?;

    Ok(())
}
