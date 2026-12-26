//! Profile lifetime and I/O. The pack chooses the path and when PC saves apply.
//! Keep the PAL server in charge of file operations and retries.
use ee_oracle::{
    mc::{Card, Mc},
    snapfile::Wr,
};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

fn empty_image() -> Vec<u8> {
    let mut mc = Mc::default();
    mc.loaded = true;
    let mut empty = Wr::new();
    mc.save(&mut empty);
    mc.cards[0] = Some(Card::blank());
    let mut w = Wr::new();
    mc.save(&mut w);
    // Mc::save has one loaded byte and one presence byte before port 0.
    // The difference from an unloaded slot is exactly the server's payload.
    let mut image = b"RAC2MC01".to_vec();
    image.extend_from_slice(&w.0[2..2 + w.0.len() - empty.0.len()]);
    image
}

/// Publish a complete file exclusively. A concurrent creator always wins.
pub fn ensure(path: &Path) -> io::Result<bool> {
    if path.try_exists()? {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let staging = path.with_extension(format!(
        "init-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    let mut f = fs::File::create_new(&staging)?;
    let result = (|| {
        f.write_all(&empty_image())?;
        f.sync_all()?;
        drop(f);
        match fs::hard_link(&staging, path) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e),
        }
    })();
    let _ = fs::remove_file(staging);
    result
}

/// The PAL server exposes the failed image but logs the OS error internally.
/// Diagnose a pending replace without creating or changing any profile file.
pub fn failure(path: &Path, needed: usize) -> String {
    #[cfg(windows)]
    {
        use std::os::windows::{ffi::OsStrExt, fs::OpenOptionsExt};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetDiskFreeSpaceExW(
                dir: *const u16,
                free: *mut u64,
                total: *mut u64,
                volume: *mut u64,
            ) -> i32;
        }
        let dir = path.parent().unwrap_or(Path::new("."));
        let wide: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // SAFETY: NUL-terminated directory, valid u64 out pointer and two optional null outputs.
        if unsafe {
            GetDiskFreeSpaceExW(
                wide.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        } != 0
            && free < needed as u64
        {
            return io::Error::from_raw_os_error(112).to_string();
        }
        if path.exists() {
            if path.metadata().is_ok_and(|m| m.permissions().readonly()) {
                return io::Error::from_raw_os_error(5).to_string();
            }
            // DELETE access is required for replacement. No delete-on-close flag.
            if let Err(e) = fs::OpenOptions::new().access_mode(0x10000).open(path) {
                return e.to_string();
            }
        }
    }
    io::Error::from(io::ErrorKind::PermissionDenied).to_string()
}
