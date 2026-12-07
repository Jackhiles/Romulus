//! SQLite on the Vita.
//!
//! SQLite's unix VFS treats any path that doesn't start with `/` as relative and puts the
//! current folder in front of it, which turns `ux0:data/Romulus/library.sqlite` into a
//! path that doesn't exist. Its locks also need POSIX record locks, which the Vita's
//! file system lacks. So Romulus registers, as the default, a copy of the lock-free
//! `unix-none` VFS that takes paths as they are. Only Romulus opens its database.

use rusqlite::ffi;
use std::ffi::{CStr, c_char, c_int};
use std::sync::OnceLock;

unsafe extern "C" fn full_pathname(
    _vfs: *mut ffi::sqlite3_vfs,
    name: *const c_char,
    n_out: c_int,
    out: *mut c_char,
) -> c_int {
    // SAFETY: SQLite passes a NUL-terminated name and an `out` buffer of `n_out` bytes.
    unsafe {
        let len = CStr::from_ptr(name).to_bytes().len();
        if len + 1 > n_out.max(0) as usize {
            return ffi::SQLITE_CANTOPEN;
        }
        std::ptr::copy_nonoverlapping(name, out, len + 1);
    }
    ffi::SQLITE_OK
}

/// Make the Vita-friendly VFS SQLite's default. Safe to call more than once.
pub fn install() -> Result<(), String> {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    DONE.get_or_init(|| {
        // SAFETY: `sqlite3_vfs_find` initialises SQLite and returns a static VFS or null.
        // The copy is leaked, so it outlives every connection, as SQLite requires.
        unsafe {
            let base = ffi::sqlite3_vfs_find(c"unix-none".as_ptr());
            if base.is_null() {
                return Err("SQLite has no unix-none VFS".into());
            }
            let mut vfs = std::ptr::read(base);
            vfs.zName = c"romulus".as_ptr();
            vfs.pNext = std::ptr::null_mut();
            vfs.xFullPathname = Some(full_pathname);
            let vfs = Box::leak(Box::new(vfs));
            match ffi::sqlite3_vfs_register(vfs, 1) {
                ffi::SQLITE_OK => Ok(()),
                rc => Err(format!("could not register SQLite's file layer ({rc})")),
            }
        }
    })
    .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_a_relative_path_as_given() {
        install().unwrap();
        install().unwrap();
        let dir = format!("target/vfs-test-{}", std::process::id());
        std::fs::create_dir_all(&dir).unwrap();
        let path = format!("{dir}/lib.sqlite");
        let cache = library_cache::Cache::open(std::path::Path::new(&path)).unwrap();
        drop(cache);
        assert!(std::path::Path::new(&path).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
