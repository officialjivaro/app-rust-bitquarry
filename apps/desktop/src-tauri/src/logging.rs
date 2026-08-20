use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

const LOG_FILE: &str = "BitQuarry.log";
const PREVIOUS_LOG_FILE: &str = "BitQuarry.log.1";
const MAX_LOG_BYTES: u64 = 1024 * 1024;

#[derive(Clone)]
struct RotatingMakeWriter {
    inner: Arc<Mutex<RotatingFile>>,
}

struct RotatingWriter {
    inner: Arc<Mutex<RotatingFile>>,
}

struct RotatingFile {
    directory: PathBuf,
    file: File,
    length: u64,
}

impl RotatingFile {
    fn open(directory: &Path) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        let current = directory.join(LOG_FILE);
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&current)?;
        let length = file.metadata()?.len();
        Ok(Self {
            directory: directory.to_path_buf(),
            file,
            length,
        })
    }

    fn rotate(&mut self) -> io::Result<()> {
        let current = self.directory.join(LOG_FILE);
        let previous = self.directory.join(PREVIOUS_LOG_FILE);
        match fs::remove_file(&previous) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if current.exists() {
            fs::rename(&current, &previous)?;
        }
        self.file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&current)?;
        self.length = 0;
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for RotatingMakeWriter {
    type Writer = RotatingWriter;

    fn make_writer(&'a self) -> Self::Writer {
        RotatingWriter {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl Write for RotatingWriter {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| io::Error::other("log writer lock was poisoned"))?;
        let incoming = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
        if inner.length > 0 && inner.length.saturating_add(incoming) > MAX_LOG_BYTES {
            inner.rotate()?;
        }
        inner.file.write_all(buffer)?;
        inner.length = inner.length.saturating_add(incoming);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner
            .lock()
            .map_err(|_| io::Error::other("log writer lock was poisoned"))?
            .file
            .flush()
    }
}

pub fn initialize(directory: &Path) -> io::Result<()> {
    let writer = RotatingMakeWriter {
        inner: Arc::new(Mutex::new(RotatingFile::open(directory)?)),
    };
    let filter = EnvFilter::new("off,bitquarry_desktop_lib=info");
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_target(false)
        .compact()
        .with_writer(writer)
        .try_init()
        .map_err(|error| io::Error::other(format!("cannot initialize diagnostics: {error}")))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Write;
    use std::sync::{Arc, Mutex};

    use super::{LOG_FILE, MAX_LOG_BYTES, PREVIOUS_LOG_FILE, RotatingFile, RotatingWriter};

    fn writer(directory: &std::path::Path) -> RotatingWriter {
        RotatingWriter {
            inner: Arc::new(Mutex::new(
                RotatingFile::open(directory).expect("open rotating log"),
            )),
        }
    }

    #[test]
    fn writer_creates_and_flushes_the_current_log() {
        let directory = tempfile::tempdir().expect("create temp directory");
        let mut output = writer(directory.path());
        output.write_all(b"safe diagnostic\n").expect("write log");
        output.flush().expect("flush log");
        assert_eq!(
            fs::read(directory.path().join(LOG_FILE)).expect("read log"),
            b"safe diagnostic\n"
        );
    }

    #[test]
    fn writer_keeps_only_one_rotated_log() {
        let directory = tempfile::tempdir().expect("create temp directory");
        let mut output = writer(directory.path());
        output
            .write_all(&vec![b'a'; MAX_LOG_BYTES as usize])
            .expect("fill current log");
        output.write_all(b"next").expect("trigger rotation");
        output.flush().expect("flush rotated log");
        assert_eq!(
            fs::metadata(directory.path().join(PREVIOUS_LOG_FILE))
                .expect("previous log metadata")
                .len(),
            MAX_LOG_BYTES
        );
        assert_eq!(
            fs::read(directory.path().join(LOG_FILE)).expect("read new log"),
            b"next"
        );
    }
}
