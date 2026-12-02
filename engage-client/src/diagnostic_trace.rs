//! Optional probe telemetry. Durable AP journals use their own store.
use std::{fs, io::{self, Write}, sync::{Mutex, atomic::{AtomicBool, Ordering}}};

const FILE_LIMIT: u64 = 1024 * 1024;
const MARKER: &str = "sd:/engage/archipelago/probe/diagnostic-traces.enabled";
static ENABLED: AtomicBool = AtomicBool::new(false);
static OUTPUT: Mutex<()> = Mutex::new(());

pub fn initialize() {
    // Combat-assist qualification is a separate build and needs its test evidence.
    ENABLED.store(
        !cfg!(feature = "release-profile") || cfg!(feature = "combat-assist")
            || fs::metadata(MARKER).is_ok_and(|metadata| metadata.is_file()),
        Ordering::Relaxed,
    );
}

pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

pub fn append(file: &str, body: &[u8]) -> io::Result<()> {
    if body.len() as u64 > FILE_LIMIT {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "probe trace record exceeds limit"));
    }
    let Ok(_output) = OUTPUT.try_lock() else { return Ok(()); };
    fs::create_dir_all(crate::DIRECTORY)?;
    let path = format!("{}/{file}", crate::DIRECTORY);
    match fs::metadata(&path) {
        Ok(metadata) if metadata.len().saturating_add(body.len() as u64) > FILE_LIMIT => {
            let previous = format!("{path}.previous");
            match fs::remove_file(&previous) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            fs::rename(&path, &previous)?;
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::OpenOptions::new().create(true).append(true).open(path)?.write_all(body)
}
