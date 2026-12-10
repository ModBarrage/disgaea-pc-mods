//! The real [`Host`]: files through `std::fs`, the process calls through [`raw`] (SPEC B53).

use super::raw::{self, Child};
use crate::{Host, LogState};
use std::io;
use std::time::{Instant, UNIX_EPOCH};
use std::{fs, thread, time::Duration};

pub(crate) struct Real {
    origin: Instant,
    child: Option<Child>,
}

impl Real {
    pub(crate) fn new() -> Self {
        Self {
            origin: Instant::now(),
            child: None,
        }
    }
}

fn absent<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

impl Host for Real {
    fn read(&mut self, path: &str) -> io::Result<Option<Vec<u8>>> {
        absent(fs::read(path))
    }

    fn folders(&mut self, path: &str) -> io::Result<Vec<String>> {
        let Some(entries) = absent(fs::read_dir(path))? else {
            return Ok(Vec::new());
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        Ok(names)
    }

    fn create_folder(&mut self, path: &str) -> io::Result<()> {
        fs::create_dir_all(path)
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> io::Result<()> {
        fs::write(path, bytes)
    }

    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn running(&mut self) -> io::Result<bool> {
        raw::process_running("dis1_st.exe")
    }

    fn log_state(&mut self, path: &str) -> io::Result<LogState> {
        let Some(metadata) = absent(fs::metadata(path))? else {
            return Ok(None);
        };
        let modified = metadata
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        Ok(Some((metadata.len(), modified)))
    }

    fn start(&mut self, exe: &str, line: &str, folder: &str) -> io::Result<u32> {
        let (child, pid) = Child::start(exe, line, folder)?;
        self.child = Some(child);
        Ok(pid)
    }

    fn exited(&mut self) -> bool {
        self.child.as_ref().is_none_or(Child::exited)
    }

    fn stop(&mut self) {
        if let Some(child) = &self.child {
            child.stop();
        }
    }

    fn sleep(&mut self, ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }

    fn elapsed_ms(&mut self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}
