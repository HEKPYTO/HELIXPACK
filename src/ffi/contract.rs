use crate::error::Error;

pub const HELIXPACK_OK: i32 = 0;
pub const HELIXPACK_ERR_INVALID_ARGUMENT: i32 = 1;
pub const HELIXPACK_ERR_NOT_FOUND: i32 = 2;
pub const HELIXPACK_ERR_BUFFER_TOO_SMALL: i32 = 3;
pub const HELIXPACK_ERR_IO: i32 = 4;
pub const HELIXPACK_ERR_CORRUPT: i32 = 5;
pub const HELIXPACK_ERR_UNSUPPORTED: i32 = 6;
pub const HELIXPACK_ERR_CALLBACK: i32 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExtractWrite {
    Copy,
    Return(i32),
}

pub(crate) fn error_code(err: Error) -> i32 {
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

pub(crate) fn validate_open_arguments(path_null: bool, out_null: bool) -> i32 {
    if path_null || out_null {
        HELIXPACK_ERR_INVALID_ARGUMENT
    } else {
        HELIXPACK_OK
    }
}

pub(crate) fn validate_list_arguments(archive_null: bool, callback_present: bool) -> i32 {
    if archive_null || !callback_present {
        HELIXPACK_ERR_INVALID_ARGUMENT
    } else {
        HELIXPACK_OK
    }
}

pub(crate) fn validate_extract_arguments(
    archive_null: bool,
    written_null: bool,
    out_null: bool,
    out_len: usize,
) -> i32 {
    if archive_null || written_null || (out_null && out_len != 0) {
        HELIXPACK_ERR_INVALID_ARGUMENT
    } else {
        HELIXPACK_OK
    }
}

pub(crate) fn plan_extract_write(out_null: bool, out_len: usize, required: usize) -> ExtractWrite {
    if out_null {
        if required == 0 {
            ExtractWrite::Return(HELIXPACK_OK)
        } else {
            ExtractWrite::Return(HELIXPACK_ERR_BUFFER_TOO_SMALL)
        }
    } else if out_len < required {
        ExtractWrite::Return(HELIXPACK_ERR_BUFFER_TOO_SMALL)
    } else {
        ExtractWrite::Copy
    }
}

pub(crate) fn callback_status(result: i32) -> i32 {
    if result == 0 {
        HELIXPACK_OK
    } else {
        HELIXPACK_ERR_CALLBACK
    }
}
