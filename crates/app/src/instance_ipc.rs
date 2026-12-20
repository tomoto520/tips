//! Local IPC for waking the already-running Tips instance.
//!
//! Unix uses a Unix domain socket under `<data_dir>/tips-ipc.sock`; Windows
//! uses a per-data-dir named pipe (`\\.\pipe\tips-<hash>`). A second launch
//! sends `show-window` before exiting with code 3; the first instance raises,
//! focuses and re-asserts always-on-top on its main window.

#![cfg_attr(not(feature = "gpui-component-ui"), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const IPC_SHOW_WINDOW: &str = "show-window";
#[cfg(unix)]
pub const SOCKET_FILE_NAME: &str = "tips-ipc.sock";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcCommand {
    ShowWindow,
}

pub fn parse_command(raw: &str) -> Option<IpcCommand> {
    let line = raw.trim_matches(|c| matches!(c, '\r' | '\n' | ' ' | '\t'));
    if line == IPC_SHOW_WINDOW {
        Some(IpcCommand::ShowWindow)
    } else {
        None
    }
}

#[cfg(unix)]
pub fn ipc_socket_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SOCKET_FILE_NAME)
}

/// Deterministic per-data-dir named pipe path used on Windows.
#[allow(dead_code)]
pub fn windows_pipe_name(data_dir: &Path) -> String {
    let normalized = data_dir
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    // FNV-1a 64-bit: stable across runs and cheap to compute.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!(r"\\.\pipe\tips-{hash:016x}")
}

pub struct InstanceServer {
    rx: Receiver<IpcCommand>,
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
    endpoint: String,
    cleanup_path: Option<PathBuf>,
}

impl InstanceServer {
    pub fn start(data_dir: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            unix_impl::start(data_dir)
        }
        #[cfg(windows)]
        {
            windows_impl::start(data_dir)
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = data_dir;
            Err("local IPC is not supported on this platform".to_string())
        }
    }

    pub fn try_recv(&self) -> Result<IpcCommand, TryRecvError> {
        self.rx.try_recv()
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        #[cfg(unix)]
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
        #[cfg(not(unix))]
        {
            // The Windows server thread may be blocked in ConnectNamedPipe
            // until the next client connects; detach instead of hanging exit.
            let _ = self.join.take();
        }
        if let Some(path) = &self.cleanup_path {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Ask the already-running instance to show/focus its window.
pub fn send_show_window(data_dir: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        unix_impl::send_show_window(data_dir)
    }
    #[cfg(windows)]
    {
        windows_impl::send_show_window(data_dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = data_dir;
        Err("local IPC is not supported on this platform".to_string())
    }
}

#[cfg(unix)]
mod unix_impl {
    use super::*;
    use std::io::{ErrorKind, Read, Write};
    use std::os::unix::net::{UnixListener, UnixStream};

    pub(super) fn start(data_dir: &Path) -> Result<InstanceServer, String> {
        std::fs::create_dir_all(data_dir)
            .map_err(|err| format!("create data dir {}: {err}", data_dir.display()))?;
        let path = ipc_socket_path(data_dir);
        match std::fs::symlink_metadata(&path) {
            Ok(meta) => {
                if meta.file_type().is_dir() {
                    return Err(format!("IPC socket path {} is a directory", path.display()));
                }
                // The single-instance lock is already held, so any leftover
                // socket file belongs to a crashed process and is stale.
                std::fs::remove_file(&path)
                    .map_err(|err| format!("remove stale IPC socket {}: {err}", path.display()))?;
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => {
                return Err(format!("inspect IPC socket path {}: {err}", path.display()));
            }
        }
        let listener = UnixListener::bind(&path)
            .map_err(|err| format!("bind IPC socket {}: {err}", path.display()))?;
        listener
            .set_nonblocking(true)
            .map_err(|err| format!("set IPC socket nonblocking: {err}"))?;
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let join = thread::Builder::new()
            .name("tips-instance-ipc".to_string())
            .spawn(move || {
                while !stop_thread.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _addr)) => {
                            let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                            let mut buf = [0u8; 128];
                            let n = stream.read(&mut buf).unwrap_or(0);
                            let text = String::from_utf8_lossy(&buf[..n]);
                            if let Some(cmd) = parse_command(&text) {
                                let _ = tx.send(cmd);
                                let _ = stream.write_all(b"ok\n");
                                let _ = stream.flush();
                            }
                        }
                        Err(err) if err.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(20)),
                    }
                }
            })
            .map_err(|err| format!("spawn IPC server thread: {err}"))?;
        Ok(InstanceServer {
            rx,
            stop,
            join: Some(join),
            endpoint: path.display().to_string(),
            cleanup_path: Some(path),
        })
    }

    pub(super) fn send_show_window(data_dir: &Path) -> Result<(), String> {
        let path = ipc_socket_path(data_dir);
        let mut stream = UnixStream::connect(&path)
            .map_err(|err| format!("connect IPC socket {}: {err}", path.display()))?;
        stream
            .set_write_timeout(Some(Duration::from_millis(800)))
            .ok();
        stream
            .set_read_timeout(Some(Duration::from_millis(800)))
            .ok();
        stream
            .write_all(format!("{IPC_SHOW_WINDOW}\n").as_bytes())
            .map_err(|err| format!("send show-window to {}: {err}", path.display()))?;
        let _ = stream.flush();
        let mut ack = [0u8; 8];
        let _ = stream.read(&mut ack);
        Ok(())
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::*;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, GetLastError,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
        ReadFile, WriteFile,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        WaitNamedPipeW,
    };

    fn wide(input: &str) -> Vec<u16> {
        input.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn start(data_dir: &Path) -> Result<InstanceServer, String> {
        let name = windows_pipe_name(data_dir);
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        let thread_name = name.clone();
        let join = thread::Builder::new()
            .name("tips-instance-ipc".to_string())
            .spawn(move || {
                let name_w = wide(&thread_name);
                while !stop_thread.load(Ordering::Relaxed) {
                    let handle = unsafe {
                        CreateNamedPipeW(
                            name_w.as_ptr(),
                            PIPE_ACCESS_DUPLEX,
                            PIPE_TYPE_BYTE
                                | PIPE_READMODE_BYTE
                                | PIPE_WAIT
                                | PIPE_REJECT_REMOTE_CLIENTS,
                            PIPE_UNLIMITED_INSTANCES,
                            256,
                            256,
                            0,
                            std::ptr::null(),
                        )
                    };
                    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                        thread::sleep(Duration::from_millis(50));
                        continue;
                    }
                    let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
                    if connected == 0 {
                        let err = unsafe { GetLastError() };
                        if err != ERROR_PIPE_CONNECTED {
                            unsafe {
                                CloseHandle(handle);
                            }
                            thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                    }
                    let mut buf = [0u8; 128];
                    let mut read = 0u32;
                    let ok = unsafe {
                        ReadFile(
                            handle,
                            buf.as_mut_ptr(),
                            buf.len() as u32,
                            &mut read,
                            std::ptr::null_mut(),
                        )
                    };
                    if ok != 0 {
                        let text = String::from_utf8_lossy(&buf[..read as usize]);
                        if let Some(cmd) = parse_command(&text) {
                            let _ = tx.send(cmd);
                            let ack = b"ok\n";
                            let mut written = 0u32;
                            unsafe {
                                WriteFile(
                                    handle,
                                    ack.as_ptr(),
                                    ack.len() as u32,
                                    &mut written,
                                    std::ptr::null_mut(),
                                );
                            }
                        }
                    }
                    unsafe {
                        DisconnectNamedPipe(handle);
                        CloseHandle(handle);
                    }
                }
            })
            .map_err(|err| format!("spawn IPC server thread: {err}"))?;
        Ok(InstanceServer {
            rx,
            stop,
            join: Some(join),
            endpoint: name,
            cleanup_path: None,
        })
    }

    pub(super) fn send_show_window(data_dir: &Path) -> Result<(), String> {
        let name = windows_pipe_name(data_dir);
        let name_w = wide(&name);
        let message = format!("{IPC_SHOW_WINDOW}\n");
        let mut last_err = String::new();
        for _ in 0..10 {
            let handle = unsafe {
                CreateFileW(
                    name_w.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    std::ptr::null_mut(),
                )
            };
            if handle != INVALID_HANDLE_VALUE && !handle.is_null() {
                let mut written = 0u32;
                let ok = unsafe {
                    WriteFile(
                        handle,
                        message.as_ptr(),
                        message.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    )
                };
                if ok != 0 {
                    let mut ack = [0u8; 8];
                    let mut read = 0u32;
                    unsafe {
                        ReadFile(
                            handle,
                            ack.as_mut_ptr(),
                            ack.len() as u32,
                            &mut read,
                            std::ptr::null_mut(),
                        );
                        CloseHandle(handle);
                    }
                    return Ok(());
                }
                last_err = format!("WriteFile failed: {}", unsafe { GetLastError() });
                unsafe {
                    CloseHandle(handle);
                }
            } else {
                last_err = format!("CreateFile failed: {}", unsafe { GetLastError() });
            }
            unsafe {
                WaitNamedPipeW(name_w.as_ptr(), 200);
            }
            thread::sleep(Duration::from_millis(25));
        }
        Err(format!("connect named pipe {name}: {last_err}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

    fn temp_dir(tag: &str) -> PathBuf {
        let n = NEXT_TEMP.fetch_add(1, AtomicOrdering::Relaxed);
        let dir = std::env::temp_dir().join(format!("tips-ipc-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_show_window_command_only() {
        assert_eq!(parse_command("show-window"), Some(IpcCommand::ShowWindow));
        assert_eq!(
            parse_command("  show-window\r\n"),
            Some(IpcCommand::ShowWindow)
        );
        assert_eq!(parse_command("quit"), None);
        assert_eq!(parse_command(""), None);
    }

    #[test]
    fn windows_pipe_name_is_stable_and_data_dir_specific() {
        let a = windows_pipe_name(Path::new("/tmp/Tips-A"));
        let b = windows_pipe_name(Path::new("/tmp/tips-a"));
        let c = windows_pipe_name(Path::new("/tmp/tips-b"));
        assert!(a.starts_with(r"\\.\pipe\tips-"));
        assert_eq!(a, b, "normalized data dir should hash identically");
        assert_ne!(a, c);
    }

    #[cfg(unix)]
    #[test]
    fn unix_server_receives_show_window_and_removes_socket_on_drop() {
        let dir = temp_dir("server");
        let socket = ipc_socket_path(&dir);
        let server = InstanceServer::start(&dir).unwrap();
        assert_eq!(server.endpoint(), socket.display().to_string());
        assert!(
            socket.exists(),
            "socket file should exist while server runs"
        );

        send_show_window(&dir).unwrap();
        let mut got = None;
        for _ in 0..100 {
            match server.try_recv() {
                Ok(cmd) => {
                    got = Some(cmd);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        assert_eq!(got, Some(IpcCommand::ShowWindow));

        send_show_window(&dir).unwrap();
        let mut second = None;
        for _ in 0..100 {
            if let Ok(cmd) = server.try_recv() {
                second = Some(cmd);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(second, Some(IpcCommand::ShowWindow));

        drop(server);
        assert!(!socket.exists(), "socket file should be removed on drop");
        assert!(send_show_window(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn stale_socket_file_is_replaced_on_start() {
        let dir = temp_dir("stale");
        let socket = ipc_socket_path(&dir);
        std::fs::write(&socket, b"stale").unwrap();
        assert!(socket.is_file());
        let server = InstanceServer::start(&dir).unwrap();
        send_show_window(&dir).unwrap();
        let mut got = None;
        for _ in 0..100 {
            if let Ok(cmd) = server.try_recv() {
                got = Some(cmd);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(got, Some(IpcCommand::ShowWindow));
        drop(server);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
