//! Pseudo-terminal (PTY) management.
//!
//! Spawns shell processes attached to a pseudo-terminal and exposes their
//! input and output streams. Uses ConPTY on Windows and the native PTY
//! interface on Unix-like systems.
//!
//! ```no_run
//! use std::io::Read;
//! use woop_pty::{Pty, PtySize, ShellCommand};
//!
//! let mut pty = Pty::spawn(&ShellCommand::default_shell(), PtySize::new(24, 80))?;
//! let mut reader = pty.take_reader()?;
//! pty.write_all(b"echo hello\r")?;
//!
//! let mut buf = [0u8; 4096];
//! let n = reader.read(&mut buf)?;
//! println!("{}", String::from_utf8_lossy(&buf[..n]));
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use portable_pty::{Child, CommandBuilder, MasterPty, native_pty_system};

/// Errors produced while creating or controlling a pseudo-terminal.
#[derive(Debug, thiserror::Error)]
pub enum PtyError {
    /// The pseudo-terminal could not be created.
    #[error("failed to open pseudo-terminal: {0}")]
    Open(String),
    /// The shell process could not be started.
    #[error("failed to spawn `{program}`: {message}")]
    Spawn {
        /// Program that failed to start.
        program: String,
        /// Underlying error message.
        message: String,
    },
    /// The pseudo-terminal could not be resized.
    #[error("failed to resize pseudo-terminal: {0}")]
    Resize(String),
    /// An I/O stream of the pseudo-terminal could not be obtained.
    #[error("pseudo-terminal stream unavailable: {0}")]
    Stream(String),
    /// Reading from or writing to the pseudo-terminal failed.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// Input was refused because too much is already waiting for the
    /// process, which is not reading it.
    #[error("the process is not reading its input; {0} bytes were not sent")]
    InputBacklog(usize),
}

/// Result type used throughout this crate.
pub type Result<T, E = PtyError> = std::result::Result<T, E>;

/// Size of the terminal, in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    /// Number of visible rows.
    pub rows: u16,
    /// Number of visible columns.
    pub cols: u16,
}

impl PtySize {
    /// Creates a size of `rows` by `cols` cells.
    pub fn new(rows: u16, cols: u16) -> Self {
        Self { rows, cols }
    }
}

impl From<PtySize> for portable_pty::PtySize {
    fn from(size: PtySize) -> Self {
        Self {
            rows: size.rows,
            cols: size.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

/// Description of the process to run inside the pseudo-terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellCommand {
    /// Program to execute.
    pub program: OsString,
    /// Arguments passed to the program.
    pub args: Vec<OsString>,
    /// Working directory. Defaults to the current directory when `None`.
    pub cwd: Option<PathBuf>,
    /// Extra environment variables, added to the inherited environment.
    pub env: Vec<(OsString, OsString)>,
}

impl ShellCommand {
    /// Creates a command that runs `program` with no arguments.
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
        }
    }

    /// Appends an argument.
    pub fn arg(mut self, arg: impl Into<OsString>) -> Self {
        self.args.push(arg.into());
        self
    }

    /// Sets the working directory.
    pub fn cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = Some(cwd.into());
        self
    }

    /// Adds an environment variable.
    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }

    /// Returns the user's default shell.
    ///
    /// On Windows this is PowerShell 7 (`pwsh.exe`) when it is installed,
    /// falling back to Windows PowerShell. On Unix it is `$SHELL`, falling
    /// back to `/bin/sh`.
    pub fn default_shell() -> Self {
        #[cfg(windows)]
        {
            let program = if find_in_path("pwsh.exe").is_some() {
                "pwsh.exe"
            } else {
                "powershell.exe"
            };
            Self::new(program).arg("-NoLogo")
        }
        #[cfg(not(windows))]
        {
            let program = std::env::var_os("SHELL")
                .filter(|shell| !shell.is_empty())
                .unwrap_or_else(|| "/bin/sh".into());
            Self::new(program)
        }
    }

    /// The command for the pseudo-terminal, with the program resolved to an
    /// absolute path ([`resolve_program`]).
    fn to_builder(&self) -> std::result::Result<(CommandBuilder, PathBuf), String> {
        let program = resolve_program(&self.program)?;
        check_program(&program, &self.args)?;
        let mut builder = CommandBuilder::new(&program);
        builder.args(&self.args);
        match &self.cwd {
            Some(cwd) => builder.cwd(cwd),
            None => {
                if let Ok(cwd) = std::env::current_dir() {
                    builder.cwd(cwd);
                }
            }
        }
        builder.env("TERM", "xterm-256color");
        builder.env("COLORTERM", "truecolor");
        for (key, value) in &self.env {
            builder.env(key, value);
        }
        Ok((builder, program))
    }
}

/// Refuses what the system would not run as it is written (ADR 0047, 0048):
/// - a program whose name does not end in a known extension: the system and
///   the library that starts it would look for another file in its place;
/// - batch files whose path or arguments `cmd.exe`, which runs them, would
///   read in another way: some would run another command.
#[cfg(windows)]
fn check_program(program: &std::path::Path, args: &[OsString]) -> std::result::Result<(), String> {
    /// Longest command line `cmd.exe` reads, less what it is started with.
    const MAX_LINE: usize = 8_000;
    const SPECIAL: &[char] = &['&', '|', '<', '>', '^', '%', '!', '"', '(', ')', '\r', '\n'];
    let name = program.to_string_lossy();
    if name.contains(char::is_control) {
        return Err("its name has control characters".into());
    }
    let extension = name.rsplit('.').next().unwrap_or_default();
    match extension.to_ascii_lowercase().as_str() {
        "exe" | "com" => return Ok(()),
        "cmd" | "bat" => {}
        _ => return Err("it is not an .exe, .com, .cmd or .bat file".into()),
    }
    let refuse = |what: String| {
        Err(format!(
            "it is a batch file, and cmd.exe would read {what} in another way; \
             give the program that it runs instead"
        ))
    };
    // Only what is known to be read as it is written: what else separates
    // or means something depends on the version and the language.
    let spaced = name.contains(' ');
    let plain = |ch: char| {
        ch.is_alphanumeric()
            || matches!(ch, '\\' | '/' | ':' | '.' | '-' | '_' | '+' | '~' | '\'' | ' ')
            || matches!(ch, '[' | ']' | '{' | '}' | '#' | '$' | '`')
            // Between quotes, which a space brings, it takes them away.
            || ch == '@' && !spaced
    };
    let parts = || name.split(['\\', '/']).skip(1);
    let trimmed = |part: &str| part.ends_with([' ', '.']) && !matches!(part, "." | "..");
    if !name.chars().all(plain) || parts().any(trimmed) {
        return refuse("its path".into());
    }
    // With a space in the path, quotes around an argument make cmd.exe
    // leave those of the path out.
    let quoted = |arg: &str| arg.is_empty() || arg.contains([' ', '\t', '\u{b}']);
    let shown: Vec<_> = args.iter().map(|arg| arg.to_string_lossy()).collect();
    let length = |text: &str| text.encode_utf16().count() * 2 + 3;
    if length(&name) + shown.iter().map(|arg| length(arg)).sum::<usize>() > MAX_LINE * 2 {
        return Err("it is a batch file, and its command line is too long".into());
    }
    match shown
        .iter()
        .find(|arg| arg.contains(SPECIAL) || spaced && quoted(arg))
    {
        Some(arg) => refuse(format!("{arg:?}")),
        None => Ok(()),
    }
}

#[cfg(not(windows))]
fn check_program(
    _program: &std::path::Path,
    _args: &[OsString],
) -> std::result::Result<(), String> {
    Ok(())
}

/// Keeps `program` from being replaced or removed while it is started: with
/// it gone, the library would look for another file. Aliases of the store,
/// which cannot be kept, are started without it.
#[cfg(windows)]
fn keep(program: &std::path::Path) -> std::result::Result<Option<std::fs::File>, String> {
    use std::os::windows::fs::OpenOptionsExt;
    /// Others may read it, and not write or delete it.
    const SHARE_READ: u32 = 1;
    const ACCESS_DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    const CANNOT_ACCESS: i32 = 1920;
    // Something that looks at new files, such as an antivirus, is soon done.
    /// The right to run it, and to wait for it.
    const EXECUTE: u32 = 0x10_0020;
    let mut may_read = true;
    for attempt in 0.. {
        let mut how = std::fs::OpenOptions::new();
        if may_read {
            how.read(true);
        } else {
            how.access_mode(EXECUTE);
        }
        let error = match how.share_mode(SHARE_READ).open(program) {
            Ok(file) => return Ok(Some(file)),
            Err(error) => error,
        };
        match error.raw_os_error() {
            // Also what the system says of a file that is being deleted,
            // which may not be run either.
            Some(ACCESS_DENIED) if may_read => may_read = false,
            Some(CANNOT_ACCESS) => return Ok(None),
            Some(SHARING_VIOLATION) if attempt < 5 => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            _ => return Err(format!("it is being changed, or cannot be opened: {error}")),
        }
    }
    Ok(None)
}

#[cfg(not(windows))]
fn keep(_program: &std::path::Path) -> std::result::Result<Option<std::fs::File>, String> {
    Ok(None)
}

#[cfg(windows)]
fn find_in_path(program: &str) -> Option<PathBuf> {
    resolve_program_in(std::ffi::OsStr::new(program), std::env::var_os("PATH")).ok()
}

/// The absolute path a session started with `program` would run: a bare
/// name looked up in the absolute directories of `PATH`, as when starting
/// a session. Blocks on the file system: call it off the interface thread.
pub fn find_program(program: &str) -> Option<PathBuf> {
    resolve_program(std::ffi::OsStr::new(program)).ok()
}

/// Resolves the program to run to an absolute path, so the operating system
/// never looks for it elsewhere. On Windows, a bare name that is not found
/// is otherwise looked up in the current directory of the parent process,
/// which may be a folder anyone could fill (a cloned repository, a download
/// folder) and would run a planted program.
fn resolve_program(program: &std::ffi::OsStr) -> std::result::Result<PathBuf, String> {
    resolve_program_in(program, std::env::var_os("PATH"))
}

/// [`resolve_program`] with the search path given:
/// - an absolute path is kept;
/// - another path (with a separator, such as `bin/sh` or `..\x.exe`) is
///   refused;
/// - a bare name is searched in the absolute directories of `search_path`
///   only (on Windows also with the extensions of `PATHEXT`), never in the
///   current directory.
fn resolve_program_in(
    program: &std::ffi::OsStr,
    search_path: Option<OsString>,
) -> std::result::Result<PathBuf, String> {
    let path = std::path::Path::new(program);
    if path.is_absolute() {
        // Windows runs names without an extension with one of `PATHEXT`;
        // looked for here, so that what is found is what is checked.
        let parent = path.parent().unwrap_or(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return with_extensions(parent, &name, path)
            .into_iter()
            .chain([path.to_path_buf()])
            .find(|candidate| is_program(candidate))
            .ok_or_else(|| format!("`{}` is not a program", path.display()));
    }
    let text = program.to_string_lossy();
    let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    if text.is_empty() || text.contains(separators) || path.components().count() != 1 {
        return Err("must be an absolute path or a program name found in PATH".into());
    }
    // On Windows a name without an extension runs only with one from
    // `PATHEXT`, as the system looks it up: a file without an extension next
    // to it (an npm shell script beside its `.cmd`) cannot be run.
    let bare_runs = !cfg!(windows) || path.extension().is_some();
    let candidates = |dir: PathBuf| -> Vec<PathBuf> {
        bare_runs
            .then(|| dir.join(program))
            .into_iter()
            .chain(with_extensions(&dir, &text, path))
            .collect()
    };
    search_path
        .iter()
        .flat_map(std::env::split_paths)
        // Empty and relative entries would mean the current directory.
        .filter(|dir| dir.is_absolute())
        .flat_map(candidates)
        .find(|candidate| is_program(candidate))
        .ok_or_else(|| format!("`{text}` was not found in PATH"))
}

/// On Windows, a name without an extension can be run with any extension
/// of `PATHEXT` (`pwsh` for `pwsh.exe`).
#[cfg(windows)]
fn with_extensions(dir: &std::path::Path, name: &str, path: &std::path::Path) -> Vec<PathBuf> {
    if path.extension().is_some() {
        return Vec::new();
    }
    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    with_extensions_of(dir, name, &extensions)
}

/// `name` in `dir` with each extension that can be started ([`check_program`]).
#[cfg(windows)]
fn with_extensions_of(dir: &std::path::Path, name: &str, extensions: &str) -> Vec<PathBuf> {
    extensions
        .split(';')
        .filter(|extension| {
            [".exe", ".com", ".cmd", ".bat"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
        .map(|extension| dir.join(format!("{name}{extension}")))
        .collect()
}

/// Elsewhere programs are run by their exact name.
#[cfg(not(windows))]
fn with_extensions(_dir: &std::path::Path, _name: &str, _path: &std::path::Path) -> Vec<PathBuf> {
    Vec::new()
}

/// Whether `path` is a file that can be run.
fn is_program(path: &std::path::Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// Exit status of a process that ran inside a pseudo-terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitStatus {
    /// Exit code reported by the process.
    pub code: u32,
}

impl ExitStatus {
    /// Returns `true` when the process exited with code zero.
    pub fn success(self) -> bool {
        self.code == 0
    }
}

/// A process running inside a pseudo-terminal.
///
/// Dropping a `Pty` closes the pseudo-terminal and terminates the process.
pub struct Pty {
    master: Box<dyn MasterPty + Send>,
    /// `None` once handed over with [`Pty::take_writer`].
    writer: Option<Box<dyn Write + Send>>,
    child: Box<dyn Child + Send + Sync>,
    size: PtySize,
}

impl Pty {
    /// Opens a pseudo-terminal of the given size and starts `command` in it.
    pub fn spawn(command: &ShellCommand, size: PtySize) -> Result<Self> {
        let spawn_error = |message: String| PtyError::Spawn {
            program: command.program.to_string_lossy().into_owned(),
            message,
        };
        let (builder, program) = command.to_builder().map_err(spawn_error)?;
        // Kept until it started, so that it is the one that was checked.
        let _kept = keep(&program).map_err(spawn_error)?;
        if !is_program(&program) {
            return Err(spawn_error("it is gone".into()));
        }
        let pair = {
            // macOS's openpty is not safe to call from two threads at once
            // (it finds the other side through a shared buffer): one of them
            // fails. Opening is quick, so it is done one at a time everywhere.
            static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _one = OPENING
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            native_pty_system()
                .openpty(size.into())
                .map_err(|err| PtyError::Open(err.to_string()))?
        };

        let child = pair
            .slave
            .spawn_command(builder)
            .map_err(|err| spawn_error(err.to_string()))?;
        // The child holds its own handle to the slave side. Releasing ours
        // lets the reader observe end-of-file once the child exits.
        drop(pair.slave);

        let writer = pair
            .master
            .take_writer()
            .map_err(|err| PtyError::Stream(err.to_string()))?;

        Ok(Self {
            master: pair.master,
            writer: Some(writer),
            child,
            size,
        })
    }

    /// Returns a reader for the process output.
    ///
    /// Reads block until output is available, so the reader is normally
    /// moved to a dedicated thread. A read of zero bytes, or an error, means
    /// the pseudo-terminal was closed.
    pub fn take_reader(&self) -> Result<Box<dyn Read + Send>> {
        self.master
            .try_clone_reader()
            .map_err(|err| PtyError::Stream(err.to_string()))
    }

    /// Sends input to the process, as if typed on a keyboard.
    ///
    /// Blocks while the process is not reading its input and the
    /// pseudo-terminal's buffer is full. Fails once the writer was taken
    /// with [`Pty::take_writer`].
    pub fn write_all(&mut self, bytes: &[u8]) -> Result<()> {
        let writer = self
            .writer
            .as_mut()
            .ok_or_else(|| PtyError::Stream("the writer was taken".into()))?;
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }

    /// Takes the writer for the process input, so it can be used on another
    /// thread: writes block while the process is not reading. Returns `None`
    /// if it was already taken.
    pub fn take_writer(&mut self) -> Option<Box<dyn Write + Send>> {
        self.writer.take()
    }

    /// Changes the size of the pseudo-terminal.
    pub fn resize(&mut self, size: PtySize) -> Result<()> {
        if size != self.size {
            self.master
                .resize(size.into())
                .map_err(|err| PtyError::Resize(err.to_string()))?;
            self.size = size;
        }
        Ok(())
    }

    /// Returns the current size of the pseudo-terminal.
    pub fn size(&self) -> PtySize {
        self.size
    }

    /// Returns the exit status if the process has finished, without blocking.
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        Ok(self.child.try_wait()?.map(|status| ExitStatus {
            code: status.exit_code(),
        }))
    }

    /// Terminates the process.
    pub fn kill(&mut self) -> Result<()> {
        self.child.kill()?;
        Ok(())
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
        }
    }
}

impl std::fmt::Debug for Pty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pty")
            .field("size", &self.size)
            .field("pid", &self.child.process_id())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_collects_arguments_and_environment() {
        let command = ShellCommand::new("sh")
            .arg("-c")
            .arg("true")
            .cwd("/tmp")
            .env("KEY", "value");

        assert_eq!(command.program, "sh");
        assert_eq!(command.args, ["-c", "true"]);
        assert_eq!(command.cwd, Some(PathBuf::from("/tmp")));
        assert_eq!(command.env, [("KEY".into(), "value".into())]);
    }

    #[test]
    fn default_shell_is_not_empty() {
        assert!(!ShellCommand::default_shell().program.is_empty());
    }

    #[test]
    fn exit_status_success() {
        assert!(ExitStatus { code: 0 }.success());
        assert!(!ExitStatus { code: 1 }.success());
    }

    /// A directory holding a runnable file called `name`.
    fn dir_with_program(label: &str, name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("woop-pty-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create dir");
        let file = dir.join(name);
        std::fs::write(&file, "").expect("write program");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        dir
    }

    fn resolve(
        program: &str,
        search_path: Option<&std::path::Path>,
    ) -> std::result::Result<PathBuf, String> {
        resolve_program_in(
            std::ffi::OsStr::new(program),
            search_path.map(|dir| dir.as_os_str().to_owned()),
        )
    }

    #[test]
    fn bare_names_are_found_in_the_search_path_only() {
        let dir = dir_with_program("found", "woop-test-shell.exe");
        assert_eq!(
            resolve("woop-test-shell.exe", Some(&dir)),
            Ok(dir.join("woop-test-shell.exe"))
        );
        // A name that is not in the search path is never run from anywhere
        // else, such as the current directory, where a program of the same
        // name could have been planted.
        assert!(resolve("woop-test-shell.exe", None).is_err());
        let current = std::env::current_dir().expect("current dir");
        let relative = PathBuf::from(".");
        assert!(resolve("woop-test-shell.exe", Some(&relative)).is_err());
        assert!(resolve("woop-test-shell.exe", Some(&current.join("missing"))).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_without_extension_use_pathext() {
        let dir = dir_with_program("pathext", "woop-test-ext.exe");
        assert_eq!(
            resolve("woop-test-ext", Some(&dir))
                .map(|path| path.file_name().map(|name| name.to_ascii_lowercase())),
            Ok(Some("woop-test-ext.exe".into()))
        );
        // A file without an extension beside it (as npm installs a shell
        // script next to a `.cmd`) is not chosen.
        let dir = dir_with_program("pathext-bare", "woop-test-npm.cmd");
        std::fs::write(dir.join("woop-test-npm"), "#!/bin/sh\n").expect("write");
        assert_eq!(
            resolve("woop-test-npm", Some(&dir))
                .map(|path| path.file_name().map(|name| name.to_ascii_lowercase())),
            Ok(Some("woop-test-npm.cmd".into()))
        );
    }

    /// Finds an installed program the way sessions are started, so that the
    /// window can tell which agents are available ([`find_program`]).
    #[test]
    fn find_program_resolves_like_spawning() {
        assert!(find_program("woop-no-such-program-anywhere").is_none());
    }

    #[test]
    fn relative_paths_are_refused_and_absolute_ones_kept() {
        let dir = dir_with_program("paths", "woop-test-abs");
        assert!(resolve("../woop-test-abs", Some(&dir)).is_err());
        assert!(resolve("bin/woop-test-abs", Some(&dir)).is_err());
        assert!(resolve("", Some(&dir)).is_err());
        let absolute = dir.join("woop-test-abs");
        assert_eq!(
            resolve(&absolute.to_string_lossy(), None),
            Ok(absolute.clone())
        );
    }

    #[cfg(windows)]
    #[test]
    fn batch_files_take_no_arguments_that_cmd_would_read() {
        let dir = dir_with_program("batch", "woop-test-batch.cmd");
        let batch = dir.join("woop-test-batch.CMD");
        for bad in [
            "a&calc", "%PATH%", "a|b", "a>b", "a<b", "^", "!x!", "a\"b", "a\nb",
        ] {
            let command = ShellCommand::new(&batch).arg("ok").arg(bad);
            let error = Pty::spawn(&command, PtySize::new(24, 80)).expect_err(bad);
            assert!(error.to_string().contains("batch file"), "{error}");
        }
        let fine = ShellCommand::new(&batch)
            .arg("--model")
            .arg("a b-1.5:c/d=e");
        assert!(fine.to_builder().is_ok());
        // Other programs take any argument.
        std::fs::write(dir.join("woop-test-batch.exe"), "").expect("write");
        let other = ShellCommand::new(dir.join("woop-test-batch.exe")).arg("a&b");
        assert!(other.to_builder().is_ok());
    }

    /// Starts `command` and waits until it ends, or for a while.
    #[cfg(windows)]
    fn run(command: &ShellCommand) -> Result<()> {
        let mut pty = Pty::spawn(command, PtySize::new(24, 80))?;
        let mut reader = pty.take_reader()?;
        std::thread::spawn(move || {
            let mut buffer = [0; 1024];
            while matches!(reader.read(&mut buffer), Ok(read) if read > 0) {}
        });
        pty.write_all(b"\x1b[1;1R")?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while pty.try_wait()?.is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn no_other_file_is_run_in_place_of_the_one_named() {
        let dir = dir_with_program("other-file", "only.cmd");
        let mark = dir.join("ran.txt");
        let script = format!("@echo ran>\"{}\"\r\n", mark.display());
        std::fs::write(dir.join("only.cmd"), &script).expect("write");
        std::fs::write(dir.join("gone.com"), "").expect("write");
        for name in [
            "only.exe",
            "only.v2",
            "only.cmd\\",
            "only.cmd/",
            "only.cmd\\.",
            "only.cmd:$DATA",
            "only.cmd::$DATA",
            "only.cmd\t",
            "only.cmd\u{a0}",
            "only.cmd\u{3000}",
            "only.cmd\u{1}",
            "only.cmd.",
            "only.cmd ",
            "gone.exe",
        ] {
            let path = format!("{}\\{name}", dir.display());
            let command = ShellCommand::new(&path).arg("x");
            assert!(run(&command).is_err(), "{name:?} was started");
            assert!(!mark.exists(), "{name:?} ran another file");
        }
        // Without an extension Woop looks for it, and checks what it found.
        let bare = dir.join("only");
        assert!(run(&ShellCommand::new(&bare).arg("x&y")).is_err());
        assert!(!mark.exists());
        run(&ShellCommand::new(&bare).arg("x")).expect("starts");
        assert!(mark.exists(), "the harmless one runs");
    }

    #[cfg(windows)]
    #[test]
    fn a_batch_file_never_makes_cmd_run_its_neighbour() {
        let dir = dir_with_program("neighbour", "x.txt");
        let mark = dir.join("planted.txt");
        let planted = format!("@echo ran>\"{}\"\r\n", mark.display());
        for (folder, neighbour) in [
            ("s p", "s.cmd"),
            ("p&q", "p.cmd"),
            ("c,d", "c.cmd"),
            ("e;f", "e.cmd"),
            ("g=h", "g.cmd"),
            ("a (b", "a.cmd"),
            ("h p@q", "h.cmd"),
            ("i\u{a0}j", "i.cmd"),
            ("k\u{3000}l", "k.cmd"),
            ("m\u{2003}n", "m.cmd"),
        ] {
            let inside = dir.join(folder);
            std::fs::create_dir_all(&inside).expect("create");
            std::fs::write(dir.join(neighbour), &planted).expect("write");
            let program = inside.join("t.cmd");
            std::fs::write(&program, "@exit 0\r\n").expect("write");
            for arg in ["a b", "", "a\tb", "plain"] {
                let _ = run(&ShellCommand::new(&program).arg(arg));
                assert!(!mark.exists(), "{folder} with {arg:?} ran its neighbour");
            }
        }
        // A space alone is fine with arguments that need no quotes.
        let program = dir.join("s p").join("t.cmd");
        assert!(run(&ShellCommand::new(&program).arg("--continue")).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn batch_files_in_ordinary_places_are_run() {
        for path in [
            "C:\\Users\\Ana\\AppData\\Roaming\\npm\\claude.cmd",
            "C:\\Users\\Ana Paz\\AppData\\Roaming\\npm\\claude.cmd",
            "C:\\Users\\José Núñez\\npm\\x.cmd",
            "C:\\Users\\山田 太郎\\npm\\ツール.cmd",
            "C:\\node_modules\\@scope\\tool+1.2_~3\\x.bat",
            "\\\\server\\share\\O'Brien\\x.cmd",
            "D:/tools/../x.CMD",
        ] {
            let args = ["--continue".into(), "--model=a-1.5".into()];
            assert_eq!(check_program(path.as_ref(), &args), Ok(()), "{path}");
        }
        for path in [
            "C:\\Ana Paz@corp\\x.cmd",
            "C:\\p\u{3000}q\\x.cmd",
            "C:\\p\u{a0}q\\x.cmd",
            "C:\\tr \\x.cmd",
            "C:\\dot.\\x.cmd",
            "\\\\?\\C:\\x.cmd",
            "C:\\Program Files (x86)\\x.cmd",
        ] {
            assert!(check_program(path.as_ref(), &[]).is_err(), "{path}");
        }
        let long = vec!["a".repeat(9_000).into()];
        assert!(check_program("C:\\x.cmd".as_ref(), &long).is_err());
        assert!(check_program("C:\\x.exe".as_ref(), &long).is_ok());
    }

    /// Runs `script` in Windows PowerShell and gives what it prints.
    #[cfg(windows)]
    fn powershell(script: &str) -> String {
        let output = std::process::Command::new(
            find_program("powershell.exe").expect("Windows PowerShell is installed"),
        )
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .output()
        .expect("run");
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[cfg(windows)]
    #[test]
    fn a_program_whose_deletion_is_pending_is_not_started() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = dir_with_program("pending", "pending.exe");
        let program = dir.join("pending.exe");
        const DELETE: u32 = 0x1_0000;
        // Another handle keeps it there once it is marked as deleted.
        let open = std::fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(7)
            .open(&program)
            .expect("open");
        let path = program.display();
        // The older way to delete, after which the name goes on being there.
        let script = format!(
            r#"Add-Type 'using System; using System.Runtime.InteropServices;
public class K {{
 [DllImport("kernel32", CharSet=CharSet.Unicode)] public static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr x, uint d, uint f, IntPtr t);
 [DllImport("kernel32")] public static extern bool SetFileInformationByHandle(IntPtr h, int c, ref int v, uint n);
 [DllImport("kernel32")] public static extern bool CloseHandle(IntPtr h); }}'
$h = [K]::CreateFileW('{path}', 0x10000, 7, [IntPtr]::Zero, 3, 0, [IntPtr]::Zero); $one = 1
[K]::SetFileInformationByHandle($h, 4, [ref]$one, 4); [void][K]::CloseHandle($h)"#
        );
        assert!(powershell(&script).contains("True"));
        let read = std::fs::File::open(&program).expect_err("pending");
        assert_eq!(read.raw_os_error(), Some(5), "as if it might not be read");
        assert!(keep(&program).is_err());
        drop(open);
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_may_only_be_run_is_kept() {
        let dir = dir_with_program("unreadable", "unreadable.exe");
        let program = dir.join("unreadable.exe");
        // The rights to read and to run are different ones.
        let path = program.display();
        let script = format!(
            "$ErrorActionPreference = 'Stop'; $a = [IO.File]::GetAccessControl('{path}'); $me = [Security.Principal.WindowsIdentity]::GetCurrent().User; \
             $r = New-Object Security.AccessControl.FileSystemAccessRule($me, 'ReadData', 'Deny'); \
             $a.AddAccessRule($r); [IO.File]::SetAccessControl('{path}', $a); 'done'"
        );
        assert!(powershell(&script).contains("done"));
        assert!(std::fs::File::open(&program).is_err());
        let kept = keep(&program).expect("may be run");
        assert!(kept.is_some());
        assert!(std::fs::remove_file(&program).is_err(), "kept");
        drop(kept);
        std::fs::remove_file(&program).expect("no longer kept");
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_is_being_removed_is_not_started() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = dir_with_program("busy", "busy.exe");
        let program = dir.join("busy.exe");
        /// The right to delete it.
        const DELETE: u32 = 0x1_0000;
        let other = std::fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(7)
            .open(&program)
            .expect("open");
        assert!(keep(&program).is_err());
        drop(other);
        assert!(matches!(keep(&program), Ok(Some(_))));
    }

    #[cfg(windows)]
    #[test]
    fn only_what_can_be_started_is_found() {
        let dir = dir_with_program("order", "x.txt");
        std::fs::write(dir.join("tool.js"), "").expect("write");
        std::fs::write(dir.join("tool.exe"), "").expect("write");
        let names = with_extensions_of(&dir, "tool", ".JS;.VBS;.CMD;;.EXE;");
        assert_eq!(names, [dir.join("tool.CMD"), dir.join("tool.EXE")]);
    }

    #[cfg(windows)]
    #[test]
    fn the_program_cannot_be_replaced_while_it_is_started() {
        let dir = dir_with_program("kept", "kept.exe");
        let program = dir.join("kept.exe");
        let kept = keep(&program);
        assert!(matches!(kept, Ok(Some(_))));
        assert!(std::fs::remove_file(&program).is_err());
        assert!(std::fs::rename(&program, dir.join("other.exe")).is_err());
        drop(kept);
        std::fs::remove_file(&program).expect("free again");
    }

    #[test]
    fn spawning_an_unknown_program_fails_without_running_anything() {
        let command = ShellCommand::new("woop-no-such-program-anywhere");
        let error = Pty::spawn(&command, PtySize::new(24, 80)).expect_err("spawn must fail");
        assert!(error.to_string().contains("not found in PATH"), "{error}");
    }
}
