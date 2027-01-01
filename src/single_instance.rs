use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};

/// Holds the active single-instance lock/socket for the lifetime of the primary process.
pub struct SingleInstanceGuard {
    pub activate_rx: Receiver<()>,
    cleanup_path: Option<PathBuf>,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if let Some(path) = &self.cleanup_path {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Attempts to become the primary Musync instance.
///
/// - Returns `Some(SingleInstanceGuard)` if this process is the primary instance.
/// - Signals the existing instance to show/focus its window and returns `None`
///   if another instance is already running.
pub fn acquire() -> Option<SingleInstanceGuard> {
    let path = default_ipc_path();
    acquire_at(&path)
}

fn default_ipc_path() -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(runtime) = dirs::runtime_dir() {
            return runtime.join("musync.sock");
        }
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("musync")
            .join("instance.sock")
    }
    #[cfg(not(unix))]
    {
        dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("musync")
            .join("instance.port")
    }
}

#[cfg(unix)]
fn acquire_at(path: &Path) -> Option<SingleInstanceGuard> {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let try_signal_existing = |p: &Path| -> bool {
        if let Ok(mut stream) = UnixStream::connect(p) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
            let _ = stream.write_all(b"SHOW\n");
            let _ = stream.flush();
            true
        } else {
            false
        }
    };

    let listener = match UnixListener::bind(path) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if try_signal_existing(path) {
                return None;
            }
            // Stale socket from a crashed instance: remove and retry once.
            let _ = std::fs::remove_file(path);
            match UnixListener::bind(path) {
                Ok(l) => l,
                Err(_) => {
                    if try_signal_existing(path) {
                        return None;
                    }
                    // Fail open if filesystem/permissions prevent binding so user isn't locked out.
                    let (_tx, rx) = unbounded();
                    return Some(SingleInstanceGuard {
                        activate_rx: rx,
                        cleanup_path: None,
                    });
                }
            }
        }
        Err(_) => {
            // Fail open on unexpected I/O error.
            let (_tx, rx) = unbounded();
            return Some(SingleInstanceGuard {
                activate_rx: rx,
                cleanup_path: None,
            });
        }
    };

    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    let (tx, rx) = unbounded::<()>();
    spawn_unix_listener(listener, tx);
    Some(SingleInstanceGuard {
        activate_rx: rx,
        cleanup_path: Some(path.to_path_buf()),
    })
}

#[cfg(unix)]
fn spawn_unix_listener(listener: std::os::unix::net::UnixListener, tx: Sender<()>) {
    use std::io::Read;

    let _ = std::thread::Builder::new()
        .name("musync-single-instance".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else {
                    continue;
                };
                let _ = s.set_read_timeout(Some(Duration::from_millis(250)));
                let mut buf = [0u8; 32];
                let _ = s.read(&mut buf);
                if tx.send(()).is_err() {
                    break;
                }
            }
        });
}

#[cfg(not(unix))]
fn acquire_at(path: &Path) -> Option<SingleInstanceGuard> {
    use std::io::{BufRead, BufReader, Write};
    use std::net::{SocketAddr, TcpListener, TcpStream};

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    if let Ok(raw) = std::fs::read_to_string(path) {
        let mut parts = raw.split_whitespace();
        if let (Some(port_s), Some(token)) = (parts.next(), parts.next())
            && let Ok(port) = port_s.parse::<u16>()
        {
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            if let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(400)) {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                if writeln!(stream, "SHOW {token}").is_ok() && stream.flush().is_ok() {
                    let mut line = String::new();
                    let mut reader = BufReader::new(stream);
                    if reader.read_line(&mut line).is_ok() && line.trim() == "OK" {
                        return None;
                    }
                }
            }
        }
    }

    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        let (_tx, rx) = unbounded();
        return Some(SingleInstanceGuard {
            activate_rx: rx,
            cleanup_path: None,
        });
    };
    let Ok(local_addr) = listener.local_addr() else {
        let (_tx, rx) = unbounded();
        return Some(SingleInstanceGuard {
            activate_rx: rx,
            cleanup_path: None,
        });
    };
    let token = uuid::Uuid::new_v4().to_string();
    let _ = std::fs::write(path, format!("{} {token}\n", local_addr.port()));

    let (tx, rx) = unbounded::<()>();
    let _ = std::thread::Builder::new()
        .name("musync-single-instance".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else {
                    continue;
                };
                let _ = s.set_read_timeout(Some(Duration::from_millis(250)));
                let _ = s.set_write_timeout(Some(Duration::from_millis(250)));
                let mut line = String::new();
                let mut reader = BufReader::new(&mut s);
                if reader.read_line(&mut line).is_ok() && line.trim() == format!("SHOW {token}") {
                    let _ = writeln!(s, "OK");
                    let _ = s.flush();
                    if tx.send(()).is_err() {
                        break;
                    }
                }
            }
        });

    Some(SingleInstanceGuard {
        activate_rx: rx,
        cleanup_path: Some(path.to_path_buf()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ipc_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "musync-si-test-{name}-{}.sock",
            uuid::Uuid::new_v4()
        ));
        p
    }

    #[test]
    fn second_instance_signals_primary_and_returns_none() {
        let path = temp_ipc_path("dup");
        let primary = acquire_at(&path).expect("first instance should acquire");
        let second = acquire_at(&path);
        assert!(second.is_none(), "second instance should detect primary");

        primary
            .activate_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("primary should receive show signal");

        drop(primary);
        assert!(!path.exists(), "socket file should be removed on drop");
    }

    #[cfg(unix)]
    #[test]
    fn recovers_from_stale_socket_file() {
        let path = temp_ipc_path("stale");
        {
            // Bind and drop without removing the socket file to simulate a hard crash.
            let _listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        }
        assert!(path.exists());

        let primary = acquire_at(&path).expect("should clean up stale socket and acquire");
        assert!(acquire_at(&path).is_none());
        primary
            .activate_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("primary should receive signal after stale recovery");
        drop(primary);
    }
}
