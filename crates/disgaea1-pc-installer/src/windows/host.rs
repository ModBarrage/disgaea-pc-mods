//! The real [`Host`]: files through `std::fs`, processes through the launcher's raw module,
//! the registry, known folders and shortcuts through [`raw`].

use super::raw::{self, Folder, Link};
use crate::{Entry, Hive, Host, Known, Shortcut};
use disgaea1_pc_launcher::windows::raw::process_running;
use std::fs;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) struct Real;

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

    fn entry(&mut self, path: &str) -> io::Result<Entry> {
        Ok(match absent(fs::metadata(path))? {
            None => Entry::Missing,
            Some(metadata) if metadata.is_dir() => Entry::Folder,
            Some(_) => Entry::File,
        })
    }

    fn entries(&mut self, path: &str) -> io::Result<Vec<String>> {
        let Some(listing) = absent(fs::read_dir(path))? else {
            return Ok(Vec::new());
        };
        listing
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect()
    }

    fn create_folder(&mut self, path: &str) -> io::Result<()> {
        fs::create_dir(path)
    }

    fn write(&mut self, path: &str, bytes: &[u8]) -> io::Result<()> {
        fs::write(path, bytes)
    }

    fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        fs::rename(from, to)
    }

    fn remove_file(&mut self, path: &str) -> io::Result<()> {
        fs::remove_file(path)
    }

    fn remove_folder(&mut self, path: &str) -> io::Result<()> {
        fs::remove_dir(path)
    }

    fn remove_tree(&mut self, path: &str) -> io::Result<()> {
        fs::remove_dir_all(path)
    }

    fn running(&mut self, exe: &str) -> io::Result<bool> {
        process_running(exe)
    }

    fn registry(&mut self, hive: Hive, key: &str, value: &str) -> Option<String> {
        raw::registry_text(hive == Hive::LocalMachine, key, value)
    }

    fn known_folder(&mut self, folder: Known) -> io::Result<String> {
        raw::known_folder(match folder {
            Known::Desktop => Folder::Desktop,
            Known::Programs => Folder::Programs,
            Known::LocalAppData => Folder::LocalAppData,
            Known::SystemX86 => Folder::SystemX86,
        })
    }

    fn shortcut_target(&mut self, link: &str) -> io::Result<Option<String>> {
        if absent(fs::metadata(link))?.is_none() {
            return Ok(None);
        }
        raw::shortcut_target(link).map(Some)
    }

    fn write_shortcut(&mut self, shortcut: &Shortcut) -> io::Result<()> {
        raw::write_shortcut(&Link {
            file: &shortcut.link,
            target: &shortcut.target,
            folder: &shortcut.folder,
            icon: &shortcut.icon,
            description: &shortcut.description,
        })
    }

    fn now(&mut self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    }
}
