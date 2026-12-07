//! POSIX functions that bundled SQLite links against but the Vita's newlib lacks.
//! SQLite only reaches them for symlinks and file ownership, neither of which the
//! Vita's file system has.

use core::ffi::{c_char, c_int};

unsafe extern "C" {
    fn __errno() -> *mut c_int;
}

const EINVAL: c_int = 22;

/// No symlinks: every path "is not a link".
#[unsafe(no_mangle)]
pub extern "C" fn readlink(_path: *const c_char, _buf: *mut c_char, _size: usize) -> isize {
    // SAFETY: newlib's errno location for this thread.
    unsafe { *__errno() = EINVAL };
    -1
}

/// No owners: nothing to change.
#[unsafe(no_mangle)]
pub extern "C" fn fchown(_fd: c_int, _owner: u32, _group: u32) -> c_int {
    0
}
