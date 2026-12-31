use std::fmt;
use std::io;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Truncated,
    InvalidMagic,
    UnsupportedVersion { major: u16, minor: u16 },
    InvalidHeader(&'static str),
    InvalidFooter(&'static str),
    CorruptMetadata,
    InvalidLayout(&'static str),
    CorruptBlock { block: u64, reason: &'static str },
    UnsupportedCodec(u32),
    UnsupportedContentKind(u32),
    DigestMismatch,
    RecordIndexMismatch(&'static str),
    RecordNotFound,
    Usage(String),
}

impl Error {
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Usage(_) => 2,
            _ => 1,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(err) => write!(f, "I/O error: {err}"),
            Error::Truncated => write!(f, "archive is truncated"),
            Error::InvalidMagic => write!(f, "invalid archive magic"),
            Error::UnsupportedVersion { major, minor } => {
                write!(f, "unsupported archive version {major}.{minor}")
            }
            Error::InvalidHeader(reason) => write!(f, "invalid archive header: {reason}"),
            Error::InvalidFooter(reason) => write!(f, "invalid archive footer: {reason}"),
            Error::CorruptMetadata => write!(f, "archive metadata checksum mismatch"),
            Error::InvalidLayout(reason) => write!(f, "invalid archive layout: {reason}"),
            Error::CorruptBlock { block, reason } => {
                write!(f, "block {block} is corrupt: {reason}")
            }
            Error::UnsupportedCodec(id) => write!(f, "unsupported block codec id {id}"),
            Error::UnsupportedContentKind(kind) => {
                write!(f, "unsupported content kind {kind}")
            }
            Error::DigestMismatch => write!(f, "archive digest mismatch"),
            Error::RecordIndexMismatch(reason) => {
                write!(f, "record index mismatch: {reason}")
            }
            Error::RecordNotFound => write!(f, "record not found"),
            Error::Usage(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Self {
        Error::Io(err)
    }
}
