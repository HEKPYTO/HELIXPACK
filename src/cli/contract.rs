use std::io;
use std::path::Path;

use crate::error::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommandKind {
    Compress,
    Decompress,
    Test,
    List,
    Info,
    Extract,
}

impl CommandKind {
    pub(crate) fn tolerates_broken_pipe(self) -> bool {
        matches!(
            self,
            CommandKind::Test | CommandKind::List | CommandKind::Info
        )
    }
}

pub(crate) enum ExtractTarget<'a> {
    Name(&'a [u8]),
    Ordinal(u64),
}

pub(crate) fn classify_error(err: &Error, tolerate_broken_pipe: bool) -> u8 {
    if tolerate_broken_pipe
        && matches!(err, Error::Io(io_err) if io_err.kind() == io::ErrorKind::BrokenPipe)
    {
        0
    } else {
        err.exit_code()
    }
}

pub(crate) fn extract_destination(
    stdout: bool,
    output: Option<&Path>,
) -> Result<Option<&Path>, Error> {
    match (stdout, output) {
        (true, None) => Ok(None),
        (false, Some(path)) => Ok(Some(path)),
        _ => Err(Error::Usage(
            "extract requires exactly one of -o OUT or --stdout".into(),
        )),
    }
}

pub(crate) fn extract_target(
    record: Option<&[u8]>,
    ordinal: Option<u64>,
) -> Result<ExtractTarget<'_>, Error> {
    match (record, ordinal) {
        (Some(name), None) => Ok(ExtractTarget::Name(name)),
        (None, Some(ordinal)) => Ok(ExtractTarget::Ordinal(ordinal)),
        _ => Err(Error::Usage(
            "extract requires exactly one of --record or --ordinal".into(),
        )),
    }
}
