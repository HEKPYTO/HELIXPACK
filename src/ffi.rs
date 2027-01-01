#![allow(unsafe_code, clippy::missing_safety_doc)]

use std::ffi::{CStr, OsStr, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::ptr;
use std::sync::{Mutex, MutexGuard};

use crate::archive::{Archive, Selector};
use crate::error::Error;

pub const HELIXPACK_OK: i32 = 0;
pub const HELIXPACK_ERR_INVALID_ARGUMENT: i32 = 1;
pub const HELIXPACK_ERR_NOT_FOUND: i32 = 2;
pub const HELIXPACK_ERR_BUFFER_TOO_SMALL: i32 = 3;
pub const HELIXPACK_ERR_IO: i32 = 4;
pub const HELIXPACK_ERR_CORRUPT: i32 = 5;
pub const HELIXPACK_ERR_UNSUPPORTED: i32 = 6;
pub const HELIXPACK_ERR_CALLBACK: i32 = 7;

pub struct HelixpackArchive {
    archive: Mutex<Archive>,
}

#[repr(C)]
pub struct HelixpackRecordView {
    pub ordinal: u64,
    pub source_offset: u64,
    pub source_len: u64,
    pub name: *const u8,
    pub name_len: usize,
}

pub type HelixpackRecordCallback =
    Option<unsafe extern "C" fn(ctx: *mut c_void, record: *const HelixpackRecordView) -> i32>;

fn lock_archive(archive: &HelixpackArchive) -> Result<MutexGuard<'_, Archive>, i32> {
    archive.archive.lock().map_err(|_| HELIXPACK_ERR_CORRUPT)
}

fn error_code(err: Error) -> i32 {
    match err {
        Error::Io(_) => HELIXPACK_ERR_IO,
        Error::Truncated
        | Error::InvalidMagic
        | Error::InvalidHeader(_)
        | Error::InvalidFooter(_)
        | Error::CorruptMetadata
        | Error::InvalidLayout(_)
        | Error::CorruptBlock { .. }
        | Error::DigestMismatch
        | Error::RecordIndexMismatch(_) => HELIXPACK_ERR_CORRUPT,
        Error::UnsupportedCodec(_)
        | Error::UnsupportedContentKind(_)
        | Error::UnsupportedVersion { .. } => HELIXPACK_ERR_UNSUPPORTED,
        Error::RecordNotFound => HELIXPACK_ERR_NOT_FOUND,
        Error::Usage(_) => HELIXPACK_ERR_INVALID_ARGUMENT,
    }
}

fn open_impl(path: *const c_char, out: *mut *mut HelixpackArchive) -> i32 {
    if path.is_null() || out.is_null() {
        return HELIXPACK_ERR_INVALID_ARGUMENT;
    }
    unsafe {
        *out = ptr::null_mut();
    }
    let bytes = unsafe { CStr::from_ptr(path) }.to_bytes();
    #[cfg(unix)]
    let path = {
        use std::os::unix::ffi::OsStrExt;
        Path::new(OsStr::from_bytes(bytes))
    };
    #[cfg(not(unix))]
    let path = match std::str::from_utf8(bytes) {
        Ok(value) => Path::new(value),
        Err(_) => return HELIXPACK_ERR_INVALID_ARGUMENT,
    };
    match Archive::open(path) {
        Ok(archive) => {
            let handle = Box::into_raw(Box::new(HelixpackArchive {
                archive: Mutex::new(archive),
            }));
            unsafe {
                *out = handle;
            }
            HELIXPACK_OK
        }
        Err(err) => error_code(err),
    }
}

fn list_impl(
    archive: *const HelixpackArchive,
    callback: HelixpackRecordCallback,
    ctx: *mut c_void,
) -> i32 {
    if archive.is_null() {
        return HELIXPACK_ERR_INVALID_ARGUMENT;
    }
    let callback = match callback {
        Some(callback) => callback,
        None => return HELIXPACK_ERR_INVALID_ARGUMENT,
    };
    let records = {
        let archive = unsafe { &*archive };
        let guard = match lock_archive(archive) {
            Ok(guard) => guard,
            Err(code) => return code,
        };
        guard.records().collect::<Vec<_>>()
    };
    for (ordinal, record) in records.iter().enumerate() {
        let view = HelixpackRecordView {
            ordinal: ordinal as u64,
            source_offset: record.source_offset,
            source_len: record.source_len,
            name: record.name.as_ptr(),
            name_len: record.name.len(),
        };
        let result = unsafe { callback(ctx, &view) };
        if result != 0 {
            return HELIXPACK_ERR_CALLBACK;
        }
    }
    HELIXPACK_OK
}

fn extract_impl(
    archive: *mut HelixpackArchive,
    ordinal: u64,
    out: *mut u8,
    out_len: usize,
    written: *mut usize,
) -> i32 {
    if archive.is_null() || written.is_null() || (out.is_null() && out_len != 0) {
        return HELIXPACK_ERR_INVALID_ARGUMENT;
    }
    unsafe {
        *written = 0;
    }
    let bytes = {
        let archive = unsafe { &*archive };
        let mut guard = match lock_archive(archive) {
            Ok(guard) => guard,
            Err(code) => return code,
        };
        match guard.read_record(Selector::Ordinal(ordinal)) {
            Ok(bytes) => bytes,
            Err(err) => return error_code(err),
        }
    };
    let required = bytes.len();
    unsafe {
        *written = required;
    }
    if out.is_null() {
        return if required == 0 {
            HELIXPACK_OK
        } else {
            HELIXPACK_ERR_BUFFER_TOO_SMALL
        };
    }
    if out_len < required {
        return HELIXPACK_ERR_BUFFER_TOO_SMALL;
    }
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out, required);
    }
    HELIXPACK_OK
}

fn close_impl(archive: *mut HelixpackArchive) {
    if !archive.is_null() {
        unsafe {
            drop(Box::from_raw(archive));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn helixpack_open(
    path: *const c_char,
    out: *mut *mut HelixpackArchive,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| open_impl(path, out))).unwrap_or(HELIXPACK_ERR_CORRUPT)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn helixpack_list(
    archive: *const HelixpackArchive,
    callback: HelixpackRecordCallback,
    ctx: *mut c_void,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| list_impl(archive, callback, ctx)))
        .unwrap_or(HELIXPACK_ERR_CORRUPT)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn helixpack_extract(
    archive: *mut HelixpackArchive,
    ordinal: u64,
    out: *mut u8,
    out_len: usize,
    written: *mut usize,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        extract_impl(archive, ordinal, out, out_len, written)
    }))
    .unwrap_or(HELIXPACK_ERR_CORRUPT)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn helixpack_close(archive: *mut HelixpackArchive) {
    let _ = catch_unwind(AssertUnwindSafe(|| close_impl(archive)));
}
