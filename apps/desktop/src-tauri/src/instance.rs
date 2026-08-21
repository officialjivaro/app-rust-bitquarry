use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use fs2::FileExt;
use tauri::{AppHandle, Manager};

pub struct StateLock {
    file: File,
}

impl StateLock {
    pub fn acquire(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        file.try_lock_exclusive().map_err(|error| {
            if lock_is_contended(&error) {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "another BitQuarry instance owns the portable state directory",
                )
            } else {
                error
            }
        })?;
        Ok(Self { file })
    }
}

fn lock_is_contended(error: &io::Error) -> bool {
    if error.kind() == io::ErrorKind::WouldBlock {
        return true;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};

        matches!(
            error.raw_os_error(),
            Some(code)
                if code == ERROR_LOCK_VIOLATION as i32
                    || code == ERROR_SHARING_VIOLATION as i32
        )
    }
    #[cfg(not(windows))]
    false
}

impl Drop for StateLock {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.file);
    }
}

pub fn focus_main_window(app: &AppHandle) {
    if let Some(state) = app.try_state::<crate::state::DesktopState>() {
        let _ = state.transition_lifecycle(crate::lifecycle::LifecycleEvent::ActivationRequested);
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn handle_second_instance(app: &AppHandle, arguments: Vec<String>, cwd: String) {
    if let Some(state) = app.try_state::<crate::state::DesktopState>() {
        let summary = state.enqueue_activation_arguments(&arguments, Path::new(&cwd));
        crate::events::emit_activation_summary(app, summary);
    }
    focus_main_window(app);
}

#[cfg(test)]
mod tests {
    use super::StateLock;

    #[test]
    fn state_lock_excludes_a_second_owner_and_releases_on_drop() {
        let directory = tempfile::tempdir().expect("create temp directory");
        let path = directory.path().join("BitQuarry.lock");
        let first = StateLock::acquire(&path).expect("acquire first lock");
        let error = StateLock::acquire(&path)
            .err()
            .expect("a second lock must be rejected");
        assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
        drop(first);
        StateLock::acquire(&path).expect("lock should be reusable after drop");
    }
}
