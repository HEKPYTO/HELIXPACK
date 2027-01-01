use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};

use clap::{Parser, Subcommand};

use crate::archive::{Archive, Options, Selector, validate_threads};
use crate::error::Error;
use crate::format::ContentKind;

mod contract;

use contract::{CommandKind, ExtractTarget, classify_error, extract_destination, extract_target};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Parser)]
#[command(
    name = "helixpack",
    version,
    about = "Lossless, seekable archive for FASTA and FASTQ files"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Compress {
        #[arg(short = 't', long = "threads", default_value_t = 1)]
        threads: usize,
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
        input: PathBuf,
    },
    Decompress {
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
        input: PathBuf,
    },
    Test {
        input: PathBuf,
    },
    List {
        input: PathBuf,
    },
    Info {
        #[arg(long)]
        json: bool,
        input: PathBuf,
    },
    Extract {
        #[arg(long, conflicts_with = "ordinal", required_unless_present = "ordinal")]
        record: Option<OsString>,
        #[arg(long, conflicts_with = "record", required_unless_present = "record")]
        ordinal: Option<u64>,
        #[arg(long, conflicts_with = "output")]
        stdout: bool,
        #[arg(short = 'o', long = "output")]
        output: Option<PathBuf>,
        input: PathBuf,
    },
}

pub fn parse_args<I, T>(args: I) -> Result<(), clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let cli = Cli::try_parse_from(args)?;
    if let Command::Compress { threads, .. } = cli.command {
        validate_threads(threads).map_err(|err| {
            clap::Error::raw(clap::error::ErrorKind::InvalidValue, err.to_string())
        })?;
    }
    Ok(())
}

pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let command_kind = match &cli.command {
        Command::Compress { .. } => CommandKind::Compress,
        Command::Decompress { .. } => CommandKind::Decompress,
        Command::Test { .. } => CommandKind::Test,
        Command::List { .. } => CommandKind::List,
        Command::Info { .. } => CommandKind::Info,
        Command::Extract { .. } => CommandKind::Extract,
    };
    let tolerate_broken_pipe = command_kind.tolerates_broken_pipe();
    let result = match cli.command {
        Command::Compress {
            threads,
            output,
            input,
        } => compress(threads, output, input),
        Command::Decompress { output, input } => decompress(output, input),
        Command::Test { input } => test_archive(input),
        Command::List { input } => list_records(input),
        Command::Info { json, input } => info_archive(input, json),
        Command::Extract {
            record,
            ordinal,
            stdout,
            output,
            input,
        } => extract_record(record, ordinal, stdout, output, input),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let status = classify_error(&err, tolerate_broken_pipe);
            if status == 0 {
                ExitCode::SUCCESS
            } else {
                eprintln!("helixpack: {err}");
                ExitCode::from(status)
            }
        }
    }
}

fn compress(threads: usize, output: Option<PathBuf>, input: PathBuf) -> Result<(), Error> {
    validate_threads(threads)?;
    let options = Options {
        content_kind: None,
        threads,
    };
    let reader = BufReader::new(File::open(&input)?);
    match output {
        Some(path) => {
            write_atomic(&path, |file| {
                let mut writer = BufWriter::new(file);
                Archive::create(reader, &mut writer, options)?;
                writer.flush()?;
                Ok(())
            })?;
        }
        None => {
            let stdout = io::stdout();
            let mut writer = BufWriter::new(stdout.lock());
            Archive::create(reader, &mut writer, options)?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn decompress(output: Option<PathBuf>, input: PathBuf) -> Result<(), Error> {
    let mut archive = Archive::open(&input)?;
    archive.verify()?;
    match output {
        Some(path) => {
            write_atomic(&path, |file| {
                let mut writer = BufWriter::new(file);
                archive.decompress_to(&mut writer)?;
                writer.flush()?;
                Ok(())
            })?;
        }
        None => {
            let stdout = io::stdout();
            let mut writer = BufWriter::new(stdout.lock());
            archive.decompress_to(&mut writer)?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn test_archive(input: PathBuf) -> Result<(), Error> {
    let mut archive = Archive::open(&input)?;
    let report = archive.verify()?;
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    writeln!(
        out,
        "OK: {} blocks, {} records, {} bytes",
        report.block_count, report.record_count, report.original_len
    )?;
    out.flush()?;
    Ok(())
}

fn list_records(input: PathBuf) -> Result<(), Error> {
    let archive = Archive::open(&input)?;
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    for (ordinal, record) in archive.records().enumerate() {
        write!(out, "{}\t", ordinal)?;
        out.write_all(&record.name)?;
        writeln!(out, "\t{}\t{}", record.source_offset, record.source_len)?;
    }
    out.flush()?;
    Ok(())
}

fn extract_record(
    record: Option<OsString>,
    ordinal: Option<u64>,
    stdout: bool,
    output: Option<PathBuf>,
    input: PathBuf,
) -> Result<(), Error> {
    let destination = extract_destination(stdout, output.as_deref())?;
    let record = match record.as_deref() {
        Some(name) => Some(record_name_bytes(name)?),
        None => None,
    };
    let mut archive = Archive::open(&input)?;
    let bytes = match extract_target(record, ordinal)? {
        ExtractTarget::Name(name) => archive.read_record(Selector::Name(name))?,
        ExtractTarget::Ordinal(ordinal) => archive.read_record(Selector::Ordinal(ordinal))?,
    };
    match destination {
        Some(path) => {
            write_atomic(path, |file| {
                file.write_all(&bytes)?;
                Ok(())
            })?;
        }
        None => {
            let stdout = io::stdout();
            let mut writer = BufWriter::new(stdout.lock());
            writer.write_all(&bytes)?;
            writer.flush()?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn record_name_bytes(record: &OsStr) -> Result<&[u8], Error> {
    Ok(std::os::unix::ffi::OsStrExt::as_bytes(record))
}

#[cfg(not(unix))]
fn record_name_bytes(record: &OsStr) -> Result<&[u8], Error> {
    record
        .to_str()
        .map(str::as_bytes)
        .ok_or_else(|| Error::Usage("record name must be valid UTF-8".into()))
}

fn info_archive(input: PathBuf, json: bool) -> Result<(), Error> {
    let archive = Archive::open(&input)?;
    let kind = match archive.content_kind() {
        ContentKind::Generic => "generic",
        ContentKind::Fasta => "fasta",
        ContentKind::Fastq => "fastq",
    };
    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    if json {
        writeln!(
            out,
            "{{\"format\":\"helixpack v1.0\",\"content_kind\":\"{kind}\",\"original_bytes\":{},\"archive_bytes\":{},\"blocks\":{},\"records\":{},\"digest\":\"{}\"}}",
            archive.original_len(),
            archive.archive_len(),
            archive.block_count(),
            archive.record_count(),
            hex(&archive.digest())
        )?;
    } else {
        writeln!(out, "format: helixpack v1.0")?;
        writeln!(out, "content_kind: {kind}")?;
        writeln!(out, "original_bytes: {}", archive.original_len())?;
        writeln!(out, "archive_bytes: {}", archive.archive_len())?;
        writeln!(out, "blocks: {}", archive.block_count())?;
        writeln!(out, "records: {}", archive.record_count())?;
        writeln!(out, "digest: {}", hex(&archive.digest()))?;
    }
    out.flush()?;
    Ok(())
}

fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    }
}

struct TempGuard {
    path: PathBuf,
    armed: bool,
}

impl TempGuard {
    fn path(&self) -> &Path {
        &self.path
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn create_temp(path: &Path) -> Result<(TempGuard, File), Error> {
    let parent = parent_dir(path);
    let file_name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| OsString::from("helixpack-output"));
    for _ in 0..16 {
        let mut candidate = OsString::from(".");
        candidate.push(&file_name);
        candidate.push(format!(
            ".tmp.{}.{}",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let temp_path = parent.join(candidate);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => {
                return Ok((
                    TempGuard {
                        path: temp_path,
                        armed: true,
                    },
                    file,
                ));
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(Error::Io(err)),
        }
    }
    Err(Error::Io(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create temporary output file",
    )))
}

fn write_direct<T>(
    path: &Path,
    action: impl FnOnce(&mut File) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    let value = action(&mut file)?;
    let _ = file.sync_all();
    Ok(value)
}

#[cfg(unix)]
fn is_direct_device(meta: &fs::Metadata) -> bool {
    use std::os::unix::fs::FileTypeExt;
    let file_type = meta.file_type();
    file_type.is_char_device() || file_type.is_fifo()
}

#[cfg(not(unix))]
fn is_direct_device(_meta: &fs::Metadata) -> bool {
    false
}

#[cfg(unix)]
fn sync_parent_dir(path: &Path) {
    if let Ok(dir) = File::open(parent_dir(path)) {
        let _ = dir.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent_dir(_path: &Path) {}

fn write_atomic<T>(
    path: &Path,
    action: impl FnOnce(&mut File) -> Result<T, Error>,
) -> Result<T, Error> {
    let permissions = match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => {
            return Err(Error::Io(io::Error::other("output path is a directory")));
        }
        Ok(meta) if meta.is_file() => Some(meta.permissions()),
        Ok(meta) if meta.file_type().is_symlink() => None,
        Ok(meta) if is_direct_device(&meta) => return write_direct(path, action),
        Ok(_) => {
            return Err(Error::Io(io::Error::other(
                "output path is not a regular file",
            )));
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
        Err(err) => return Err(Error::Io(err)),
    };
    let (mut guard, mut file) = create_temp(path)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    let value = action(&mut file)?;
    file.sync_all()?;
    drop(file);
    fs::rename(guard.path(), path)?;
    guard.disarm();
    sync_parent_dir(path);
    Ok(value)
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}
