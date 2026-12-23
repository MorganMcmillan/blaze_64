//! The computer's disk: a sandbox that programs cannot escape.

use std::{
    io,
    path::{Path, PathBuf},
};

use cap_std::{
    ambient_authority,
    fs::{Dir, Metadata, OpenOptions, ReadDir},
    time::SystemTime,
};
use tokio::io::AsyncWriteExt;

pub const FILE_READ: u8 = 0b0;
pub const FILE_WRITE: u8 = 0b1;
pub const FILE_APPEND: u8 = 0b10;
pub const FILE_CREATE: u8 = 0b100;
pub const FILE_TRUNCATE: u8 = 0b1000;

/// Turns a path given by a program in `current_directory` into one relative to the root.
pub fn resolve(current_directory: &Path, path: &Path) -> PathBuf {
    match path.strip_prefix("/") {
        Ok(from_root) => from_root.to_path_buf(),
        Err(_) => current_directory.join(path),
    }
}

/// The root directory has an empty relative path, which the OS does not accept.
fn non_empty(path: &Path) -> &Path {
    if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    }
}

/// Every path is relative to the root directory. See [resolve] for paths given by programs.
pub struct Filesystem {
    root: Dir,
}

impl Filesystem {
    pub fn new(root_dir: &Path) -> io::Result<Self> {
        let root = Dir::open_ambient_dir(root_dir, ambient_authority())?;
        Ok(Self { root })
    }

    /// Checks if `path` is a directory.
    pub fn is_directory(&self, path: impl AsRef<Path>) -> bool {
        self.root.is_dir(non_empty(path.as_ref()))
    }

    /// Checks if `path` is a file.
    pub fn is_file(&self, path: impl AsRef<Path>) -> bool {
        self.root.is_file(path)
    }

    /// Checks if anything exists as `path`.
    pub fn exists(&self, path: impl AsRef<Path>) -> bool {
        self.root.exists(non_empty(path.as_ref()))
    }

    fn metadata(&self, path: impl AsRef<Path>) -> io::Result<Metadata> {
        self.root.metadata(non_empty(path.as_ref()))
    }

    /// Gets the size of the file at `path`.
    pub fn size(&self, path: impl AsRef<Path>) -> io::Result<u64> {
        self.metadata(path).map(|md| md.len())
    }

    /// Gets the time the file at `path` was created.
    pub fn created(&self, path: impl AsRef<Path>) -> io::Result<SystemTime> {
        self.metadata(path).and_then(|md| md.created())
    }

    /// Gets the time the file at `path` was last accessed.
    pub fn accessed(&self, path: impl AsRef<Path>) -> io::Result<SystemTime> {
        self.metadata(path).and_then(|md| md.accessed())
    }

    /// Gets the time the file at `path` was last modified.
    pub fn modified(&self, path: impl AsRef<Path>) -> io::Result<SystemTime> {
        self.metadata(path).and_then(|md| md.modified())
    }

    /// Opens `path` with a combination of the `FILE_` mode flags.
    pub fn open(&self, path: impl AsRef<Path>, mode: u8) -> io::Result<tokio::fs::File> {
        let mut options = OpenOptions::new();
        if mode & FILE_WRITE != 0 {
            options.write(true);
        } else {
            options.read(true);
        }
        if mode & FILE_APPEND != 0 {
            options.append(true);
        }
        if mode & FILE_CREATE != 0 {
            options.create(true);
        }
        if mode & FILE_TRUNCATE != 0 {
            options.truncate(true);
        }

        let file = self.root.open_with(path, &options)?;
        Ok(tokio::fs::File::from_std(file.into_std()))
    }

    /// Reads the entire contents of `path`.
    pub fn read(&self, path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
        self.root.read(path)
    }

    /// Replaces the contents of `path`, creating it if needed.
    pub async fn write(&self, path: impl AsRef<Path>, contents: &[u8]) -> io::Result<()> {
        let mut file = self.open(path, FILE_WRITE | FILE_CREATE | FILE_TRUNCATE)?;
        file.write_all(contents).await?;
        file.flush().await
    }

    /// Moves the file/directory `from` to `to`.
    pub fn rename(&self, from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
        self.root.rename(from, &self.root, to)
    }

    /// Copies the file `from` to `to`.
    pub fn copy(&self, from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
        self.root.copy(from, &self.root, to)
    }

    /// Deletes `path`, along with its contents if it is a directory.
    pub fn remove(&self, path: impl AsRef<Path>) -> io::Result<()> {
        self.root
            .remove_file(&path)
            .or_else(|_| self.root.remove_dir_all(&path))
    }

    /// Creates a new directory at `path`.
    pub fn create_directory(&self, path: impl AsRef<Path>) -> io::Result<()> {
        self.root.create_dir(path)
    }

    /// Creates an empty file at `path`.
    pub fn create_file(&self, path: impl AsRef<Path>) -> io::Result<()> {
        self.root.create(path).map(|_| ())
    }

    /// Creates an iterator for the contents of `path`.
    pub fn read_directory(&self, path: impl AsRef<Path>) -> io::Result<ReadDir> {
        self.root.read_dir(non_empty(path.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filesystem(name: &str) -> Filesystem {
        let dir = std::env::temp_dir().join(format!("blaze_64_fs_{}_{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Filesystem::new(&dir).unwrap()
    }

    #[test]
    fn paths_resolve_against_the_current_directory() {
        let cwd = Path::new("home");
        assert_eq!(resolve(cwd, Path::new("a")), Path::new("home/a"));
        assert_eq!(resolve(cwd, Path::new("/a")), Path::new("a"));
        assert!(filesystem("root").is_directory(resolve(cwd, Path::new("/"))));
    }

    #[tokio::test]
    async fn writing_replaces_the_old_contents() -> io::Result<()> {
        let fs = filesystem("write");
        fs.write("f", b"a long line").await?;
        fs.write("f", b"short").await?;
        assert_eq!(fs.read("f")?, b"short");
        Ok(())
    }

    #[test]
    fn files_can_be_moved_copied_and_removed() -> io::Result<()> {
        let fs = filesystem("moves");
        fs.create_directory("foo")?;
        fs.rename("foo", "bar")?;
        assert!(fs.is_directory("bar"));
        assert!(!fs.exists("foo"));

        fs.create_file("bar/source")?;
        fs.copy("bar/source", "bar/target")?;
        assert!(fs.is_file("bar/source") && fs.is_file("bar/target"));

        fs.remove("bar")?;
        assert!(!fs.exists("bar"));
        Ok(())
    }
}
