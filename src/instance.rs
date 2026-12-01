//! Per-data-directory activation without a network listener or UI polling.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    Open,
    ActivateOnly,
    Background,
}

#[cfg(windows)]
mod windows {
    use super::Launch;
    use anyhow::{Context, Result, ensure};
    use sha2::{Digest, Sha256};
    use std::{
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        path::Path,
        sync::Arc,
        thread,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE},
        System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForMultipleObjects},
        UI::WindowsAndMessaging::AllowSetForegroundWindow,
    };

    pub struct Instance {
        // Release the ownership marker before dropping the named activation event.
        _mutex: OwnedHandle,
        _event: OwnedHandle,
        stop: OwnedHandle,
        worker: Option<thread::JoinHandle<()>>,
        pid_file: std::path::PathBuf,
    }
    pub enum Acquisition {
        Primary(Instance),
        Activated,
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn own_handle(handle: HANDLE) -> std::io::Result<OwnedHandle> {
        if handle.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        // The creation APIs return a new handle that the caller must close.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    pub fn acquire(
        directory: &Path,
        wake: Arc<dyn Fn() + Send + Sync>,
        launch: Launch,
    ) -> Result<Acquisition> {
        std::fs::create_dir_all(directory)?;
        let normalized = directory.canonicalize()?.to_string_lossy().to_lowercase();
        let key = format!("{:x}", Sha256::digest(normalized.as_bytes()));
        let event_name = wide(&format!("Local\\DownloadManager-{key}-open"));
        let mutex_name = wide(&format!("Local\\DownloadManager-{key}-instance"));
        // Every contender holds the event before it can acquire the mutex,
        // so an activation can be queued before the owner starts its worker.
        let event =
            own_handle(unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()) })
                .context("Cannot create instance activation event")?;
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let mutex = own_handle(mutex).context("Cannot create instance mutex")?;
        let pid_file = directory.join("instance.pid");
        if existing {
            if launch != Launch::Background {
                if let Some(pid) = std::fs::read_to_string(&pid_file)
                    .ok()
                    .and_then(|v| v.trim().parse::<u32>().ok())
                {
                    // This grants the primary permission to handle the user-initiated activation.
                    unsafe { AllowSetForegroundWindow(pid) };
                }
                ensure!(
                    unsafe { SetEvent(event.as_raw_handle()) } != 0,
                    "Cannot notify the existing instance"
                );
            }
            return Ok(Acquisition::Activated);
        }
        ensure!(
            launch != Launch::ActivateOnly,
            "No running instance for this data directory"
        );
        let stop = own_handle(unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) })
            .context("Cannot create instance shutdown event")?;
        let handles = [
            stop.as_raw_handle() as usize,
            event.as_raw_handle() as usize,
        ];
        let mut instance = Instance {
            _mutex: mutex,
            _event: event,
            stop,
            worker: None,
            pid_file,
        };
        std::fs::write(&instance.pid_file, std::process::id().to_string())
            .context("Cannot record instance owner")?;
        let worker = thread::Builder::new()
            .name("instance-activation".into())
            .spawn(move || {
                let handles = [handles[0] as HANDLE, handles[1] as HANDLE];
                loop {
                    match unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, u32::MAX) } {
                        0 => break,
                        1 => wake(),
                        _ => break,
                    }
                }
            })?;
        instance.worker = Some(worker);
        Ok(Acquisition::Primary(instance))
    }
    impl Drop for Instance {
        fn drop(&mut self) {
            unsafe {
                SetEvent(self.stop.as_raw_handle());
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
            if std::fs::read_to_string(&self.pid_file)
                .ok()
                .is_some_and(|s| s == std::process::id().to_string())
            {
                let _ = std::fs::remove_file(&self.pid_file);
            }
        }
    }
}
#[cfg(windows)]
pub use windows::*;
#[cfg(target_os = "linux")]
mod linux {
    use super::Launch;
    use anyhow::{Context, Result, ensure};
    use sha2::{Digest, Sha256};
    use std::{
        io::ErrorKind,
        os::{
            linux::net::SocketAddrExt,
            unix::net::{SocketAddr, UnixDatagram},
        },
        path::Path,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        thread,
    };

    pub struct Instance {
        notify: UnixDatagram,
        stopping: Arc<AtomicBool>,
        worker: Option<thread::JoinHandle<()>>,
    }

    pub enum Acquisition {
        Primary(Instance),
        Activated,
    }

    pub fn acquire(
        directory: &Path,
        wake: Arc<dyn Fn() + Send + Sync>,
        launch: Launch,
    ) -> Result<Acquisition> {
        std::fs::create_dir_all(directory)?;
        let key = Sha256::digest(directory.canonicalize()?.as_os_str().as_encoded_bytes());
        let address = SocketAddr::from_abstract_name(format!("download-manager-{key:x}"))?;
        let notify = UnixDatagram::unbound()?;
        notify.set_nonblocking(true)?;
        let mut retry = true;
        let listener = loop {
            match UnixDatagram::bind_addr(&address) {
                Ok(listener) => break listener,
                Err(error) if error.kind() == ErrorKind::AddrInUse => {
                    if launch == Launch::Background {
                        return Ok(Acquisition::Activated);
                    }
                    match notify
                        .connect_addr(&address)
                        .and_then(|()| notify.send(b"open"))
                    {
                        Ok(_) => return Ok(Acquisition::Activated),
                        Err(error) if retry && error.kind() == ErrorKind::ConnectionRefused => {
                            retry = false;
                        }
                        Err(error) => {
                            return Err(error).context("Cannot notify the existing instance");
                        }
                    }
                }
                Err(error) => return Err(error).context("Cannot listen for instance activation"),
            }
        };
        ensure!(
            launch != Launch::ActivateOnly,
            "No running instance for this data directory"
        );
        notify.connect_addr(&address)?;
        let stopping = Arc::new(AtomicBool::new(false));
        let stopped = stopping.clone();
        let worker = thread::Builder::new()
            .name("instance-activation".into())
            .spawn(move || {
                let mut message = [0; 8];
                while let Ok(size) = listener.recv(&mut message) {
                    if stopped.load(Ordering::Relaxed) {
                        break;
                    }
                    if &message[..size] == b"open" {
                        wake();
                    }
                }
            })?;
        Ok(Acquisition::Primary(Instance {
            notify,
            stopping,
            worker: Some(worker),
        }))
    }

    impl Drop for Instance {
        fn drop(&mut self) {
            self.stopping.store(true, Ordering::Relaxed);
            let _ = self.notify.send(b"stop");
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}
#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(not(any(windows, target_os = "linux")))]
pub struct Instance;
#[cfg(not(any(windows, target_os = "linux")))]
pub enum Acquisition {
    Primary(Instance),
    Activated,
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn acquire(
    _: &std::path::Path,
    _: std::sync::Arc<dyn Fn() + Send + Sync>,
    _: Launch,
) -> anyhow::Result<Acquisition> {
    Ok(Acquisition::Primary(Instance))
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{Read, Write},
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
        sync::Arc,
        thread,
        time::{Duration, Instant},
    };

    #[test]
    fn instance_child() {
        let Some(directory) = std::env::var_os("DM_INSTANCE_TEST_DIRECTORY") else {
            return;
        };
        let directory = PathBuf::from(directory);
        let label = std::env::var("DM_INSTANCE_TEST_LABEL").unwrap();
        let launch = match std::env::var("DM_INSTANCE_TEST_MODE").unwrap().as_str() {
            "open" => Launch::Open,
            "background" => Launch::Background,
            _ => unreachable!("the test only exercises open and background launches"),
        };
        let wake = directory.join("wake");
        let acquisition = acquire(
            &directory,
            Arc::new(move || {
                let mut file = fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&wake)
                    .unwrap();
                file.write_all(b"open\n").unwrap();
            }),
            launch,
        )
        .unwrap();
        let role = directory.join(label);
        match acquisition {
            Acquisition::Primary(_instance) => {
                fs::write(role, "primary").unwrap();
                let _ = std::io::stdin().read(&mut [0]).unwrap();
            }
            Acquisition::Activated => fs::write(role, "activated").unwrap(),
        }
    }

    struct Probe(Child);

    impl Probe {
        fn start(directory: &Path, label: &str, mode: &str) -> Self {
            Self(
                Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "instance::tests::instance_child"])
                    .env("DM_INSTANCE_TEST_DIRECTORY", directory)
                    .env("DM_INSTANCE_TEST_LABEL", label)
                    .env("DM_INSTANCE_TEST_MODE", mode)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .spawn()
                    .unwrap(),
            )
        }

        fn wait(&mut self) {
            until("probe exits", || self.0.try_wait().unwrap().is_some());
            assert!(self.0.wait().unwrap().success());
        }
    }

    impl Drop for Probe {
        fn drop(&mut self) {
            if self.0.try_wait().ok().flatten().is_none() {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
    }

    fn until(reason: &str, mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < deadline, "timed out waiting for {reason}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn role(directory: &Path, label: &str) -> String {
        fs::read_to_string(directory.join(label)).unwrap_or_default()
    }

    #[test]
    fn competing_processes_activate_one_owner_and_recover_after_both_kinds_of_exit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".test-output");
        fs::create_dir_all(&root).unwrap();
        let fixture = tempfile::tempdir_in(root).unwrap();
        let directory = fixture.path();
        let mut first = Probe::start(directory, "first", "open");
        let mut second = Probe::start(directory, "second", "open");
        until("both cold launches", || {
            !role(directory, "first").is_empty() && !role(directory, "second").is_empty()
        });
        let (primary, secondary) = match (
            role(directory, "first").as_str(),
            role(directory, "second").as_str(),
        ) {
            ("primary", "activated") => (&mut first, &mut second),
            ("activated", "primary") => (&mut second, &mut first),
            roles => panic!("expected exactly one primary, got {roles:?}"),
        };
        secondary.wait();
        until("the queued cold activation", || {
            role(directory, "wake") == "open\n"
        });

        let mut quiet = Probe::start(directory, "quiet", "background");
        quiet.wait();
        assert_eq!(role(directory, "quiet"), "activated");
        thread::sleep(Duration::from_millis(150));
        assert_eq!(role(directory, "wake"), "open\n");

        let mut explicit = Probe::start(directory, "explicit", "open");
        explicit.wait();
        until("the explicit activation", || {
            role(directory, "wake") == "open\nopen\n"
        });

        drop(primary.0.stdin.take());
        primary.wait();
        let mut abrupt = Probe::start(directory, "abrupt", "open");
        until("a primary after normal shutdown", || {
            role(directory, "abrupt") == "primary"
        });
        abrupt.0.kill().unwrap();
        assert!(!abrupt.0.wait().unwrap().success());

        let mut recovered = Probe::start(directory, "recovered", "open");
        until("a primary after abrupt termination", || {
            role(directory, "recovered") == "primary"
        });
        drop(recovered.0.stdin.take());
        recovered.wait();
    }
}
