use std::borrow::Cow;
use std::io::{BufRead, BufReader, Cursor, Read, Write};
use std::sync::{Arc, Mutex};

use crate::archive::reader::Archive;
use crate::codec;
use crate::error::{
    Error, allocation_error, try_extend_from_slice, try_push, try_push_byte, try_reserve_exact,
};
use crate::format::{
    BLOCK_ENTRY_LEN, BLOCK_TARGET, BlockEntry, ContentKind, FOOTER_LEN, Footer, HEADER_LEN, Header,
    RecordMeta, encode_block_entry, encode_footer, encode_header, encode_record_entry,
    metadata_crc32c,
};

pub const MAX_THREADS: usize = 256;
pub const MAX_LINE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_FASTQ_RECORD_BYTES: usize = 64 * 1024 * 1024;
const MAX_PENDING_BYTES: usize = 64 * 1024 * 1024;
const THREADS_RANGE_MESSAGE: &str = "threads must be between 1 and 256";
const _: () = assert!(MAX_THREADS == 256);

pub fn validate_threads(threads: usize) -> Result<(), Error> {
    if threads == 0 || threads > MAX_THREADS {
        return Err(Error::Usage(THREADS_RANGE_MESSAGE.into()));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub content_kind: Option<ContentKind>,
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            content_kind: None,
            threads: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub content_kind: ContentKind,
    pub original_len: u64,
    pub archive_len: u64,
    pub block_count: u64,
    pub record_count: u64,
}

impl Archive {
    pub fn create<R: Read, W: Write>(
        mut input: R,
        mut output: W,
        options: Options,
    ) -> Result<Summary, Error> {
        validate_threads(options.threads)?;
        let mut first = [0u8; 1];
        let first_len = input.read(&mut first)?;
        let content_kind = match options.content_kind {
            Some(kind) => kind,
            None => detect_kind(first_len, first[0]),
        };
        let header_bytes = encode_header(Header { content_kind });
        output.write_all(&header_bytes)?;

        let mut writer = BlockWriter::new(&mut output, options.threads)?;
        let mut records = Vec::new();
        let total_raw = match content_kind {
            ContentKind::Generic => {
                write_generic(&mut input, first[..first_len].as_ref(), 0, &mut writer)?
            }
            ContentKind::Fasta => write_fasta(
                &mut input,
                first[..first_len].as_ref(),
                &mut writer,
                &mut records,
            )?,
            ContentKind::Fastq => write_fastq(
                &mut input,
                first[..first_len].as_ref(),
                &mut writer,
                &mut records,
            )?,
        };
        writer.finish()?;
        let BlockWriter {
            entries,
            hasher,
            total_stored,
            ..
        } = writer;

        let block_table_offset = (HEADER_LEN as u64)
            .checked_add(total_stored)
            .ok_or(Error::InvalidLayout("block table offset overflow"))?;
        let table_capacity = entries
            .len()
            .checked_mul(BLOCK_ENTRY_LEN)
            .ok_or_else(allocation_error)?;
        let mut table_bytes = Vec::new();
        try_reserve_exact(&mut table_bytes, table_capacity)?;
        for entry in &entries {
            try_extend_from_slice(&mut table_bytes, &encode_block_entry(entry))?;
        }
        output.write_all(&table_bytes)?;

        let record_index_offset = block_table_offset
            .checked_add(table_bytes.len() as u64)
            .ok_or(Error::InvalidLayout("record index offset overflow"))?;
        let mut index_bytes = Vec::new();
        for record in &records {
            encode_record_entry(record, &mut index_bytes)?;
        }
        output.write_all(&index_bytes)?;

        let footer_offset = record_index_offset
            .checked_add(index_bytes.len() as u64)
            .ok_or(Error::InvalidLayout("footer offset overflow"))?;
        let block_count = u64::try_from(entries.len())
            .map_err(|_| Error::InvalidLayout("block count overflow"))?;
        let record_count = u64::try_from(records.len())
            .map_err(|_| Error::InvalidLayout("record count overflow"))?;
        let digest = *hasher.finalize().as_bytes();
        let mut footer = Footer {
            metadata_crc32c: 0,
            block_table_offset,
            block_count,
            record_index_offset,
            record_count,
            original_len: total_raw,
            digest,
        };
        let mut footer_bytes = encode_footer(&footer);
        let crc = metadata_crc32c(
            &header_bytes,
            &table_bytes,
            &index_bytes,
            &footer_bytes[12..FOOTER_LEN],
        );
        footer.metadata_crc32c = crc;
        footer_bytes = encode_footer(&footer);
        output.write_all(&footer_bytes)?;
        output.flush()?;

        let archive_len = footer_offset
            .checked_add(FOOTER_LEN as u64)
            .ok_or(Error::InvalidLayout("archive length overflow"))?;
        Ok(Summary {
            content_kind,
            original_len: total_raw,
            archive_len,
            block_count,
            record_count,
        })
    }
}

struct PendingBlock {
    kind: ContentKind,
    raw: Vec<u8>,
    source_offset: u64,
}

struct EncodedBlock {
    source_offset: u64,
    raw_len: u64,
    stored_len: u64,
    crc32c: u32,
    codec_id: u32,
    stored: Vec<u8>,
}

struct BlockWriter<'a, W: Write> {
    output: &'a mut W,
    threads: usize,
    pending: Vec<PendingBlock>,
    pending_bytes: usize,
    entries: Vec<BlockEntry>,
    hasher: blake3::Hasher,
    total_stored: u64,
}

impl<'a, W: Write> BlockWriter<'a, W> {
    fn new(output: &'a mut W, threads: usize) -> Result<Self, Error> {
        let mut pending = Vec::new();
        try_reserve_exact(&mut pending, threads)?;
        Ok(BlockWriter {
            output,
            threads,
            pending,
            pending_bytes: 0,
            entries: Vec::new(),
            hasher: blake3::Hasher::new(),
            total_stored: 0,
        })
    }

    fn write_block(
        &mut self,
        kind: ContentKind,
        raw: &mut Vec<u8>,
        source_offset: u64,
    ) -> Result<(), Error> {
        self.hasher.update(raw);
        if self.threads == 1 {
            return self.write_serial(kind, raw, source_offset);
        }
        let raw = std::mem::take(raw);
        let raw_len = raw.len();
        try_push(
            &mut self.pending,
            PendingBlock {
                kind,
                raw,
                source_offset,
            },
        )?;
        self.pending_bytes = self.pending_bytes.saturating_add(raw_len);
        if self.pending.len() >= self.threads || self.pending_bytes >= MAX_PENDING_BYTES {
            self.flush()?;
        }
        Ok(())
    }

    fn write_serial(
        &mut self,
        kind: ContentKind,
        raw: &[u8],
        source_offset: u64,
    ) -> Result<(), Error> {
        let (codec_id, stored) = codec::try_encode_block(kind, raw)?;
        let raw_len = raw.len() as u64;
        let stored_len = stored.len() as u64;
        let entry = BlockEntry {
            source_offset,
            raw_len,
            stored_len,
            crc32c: crc32c::crc32c(&stored),
            codec_id,
        };
        self.output.write_all(&stored)?;
        self.total_stored = self
            .total_stored
            .checked_add(stored_len)
            .ok_or(Error::InvalidLayout("stored length overflow"))?;
        try_push(&mut self.entries, entry)?;
        Ok(())
    }

    fn write_encoded(&mut self, block: EncodedBlock) -> Result<(), Error> {
        let EncodedBlock {
            source_offset,
            raw_len,
            stored_len,
            crc32c,
            codec_id,
            stored,
        } = block;
        let entry = BlockEntry {
            source_offset,
            raw_len,
            stored_len,
            crc32c,
            codec_id,
        };
        self.output.write_all(&stored)?;
        self.total_stored = self
            .total_stored
            .checked_add(stored_len)
            .ok_or(Error::InvalidLayout("stored length overflow"))?;
        try_push(&mut self.entries, entry)?;
        Ok(())
    }

    fn flush(&mut self) -> Result<(), Error> {
        if self.pending.is_empty() {
            return Ok(());
        }
        self.pending_bytes = 0;
        if self.pending.len() == 1 {
            let Some(job) = self.pending.pop() else {
                return Ok(());
            };
            let block = process_block(job)?;
            return self.write_encoded(block);
        }
        let mut replacement = Vec::new();
        try_reserve_exact(&mut replacement, self.threads)?;
        let jobs = std::mem::replace(&mut self.pending, replacement);
        let blocks = process_batch(jobs)?;
        for block in blocks {
            self.write_encoded(block)?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), Error> {
        self.flush()
    }
}

fn process_block(job: PendingBlock) -> Result<EncodedBlock, Error> {
    let PendingBlock {
        kind,
        raw,
        source_offset,
    } = job;
    let raw_len = raw.len() as u64;
    let (codec_id, stored) = codec::try_encode_block(kind, &raw)?;
    let crc32c = crc32c::crc32c(&stored);
    let stored_len = stored.len() as u64;
    let stored = match stored {
        Cow::Owned(bytes) => bytes,
        Cow::Borrowed(_) => raw,
    };
    Ok(EncodedBlock {
        source_offset,
        raw_len,
        stored_len,
        crc32c,
        codec_id,
        stored,
    })
}

fn process_batch(jobs: Vec<PendingBlock>) -> Result<Vec<EncodedBlock>, Error> {
    std::thread::scope(|scope| {
        let count = jobs.len();
        let mut slots = Vec::new();
        try_reserve_exact(&mut slots, count)?;
        for job in jobs {
            try_push(&mut slots, Arc::new(Mutex::new(Some(job))))?;
        }
        let mut handles = Vec::new();
        try_reserve_exact(&mut handles, count)?;
        let mut fallback = Vec::new();
        let mut results: Vec<Option<Result<EncodedBlock, Error>>> = Vec::new();
        try_reserve_exact(&mut results, count)?;
        for _ in 0..count {
            try_push(&mut results, None)?;
        }
        for (index, slot) in slots.iter().enumerate() {
            let worker_slot = Arc::clone(slot);
            let spawned = std::thread::Builder::new().spawn_scoped(scope, move || {
                let job = match worker_slot.lock() {
                    Ok(mut guard) => guard.take(),
                    Err(_) => None,
                };
                match job {
                    Some(job) => process_block(job),
                    None => Err(Error::Io(std::io::Error::other(
                        "compression worker failed",
                    ))),
                }
            });
            match spawned {
                Ok(handle) => try_push(&mut handles, (index, handle))?,
                Err(_) => match slot.lock() {
                    Ok(mut guard) => match guard.take() {
                        Some(job) => try_push(&mut fallback, (index, job))?,
                        None => {
                            results[index] = Some(Err(Error::Io(std::io::Error::other(
                                "compression worker failed",
                            ))));
                        }
                    },
                    Err(_) => {
                        results[index] = Some(Err(Error::Io(std::io::Error::other(
                            "compression worker failed",
                        ))));
                    }
                },
            }
        }
        for (index, handle) in handles {
            results[index] = Some(match handle.join() {
                Ok(result) => result,
                Err(_) => Err(Error::Io(std::io::Error::other(
                    "compression worker failed",
                ))),
            });
        }
        for (index, job) in fallback {
            results[index] = Some(process_block(job));
        }
        let mut blocks = Vec::new();
        try_reserve_exact(&mut blocks, count)?;
        for result in results {
            match result {
                Some(Ok(block)) => try_push(&mut blocks, block)?,
                Some(Err(err)) => return Err(err),
                None => {
                    return Err(Error::Io(std::io::Error::other(
                        "compression worker failed",
                    )));
                }
            }
        }
        Ok(blocks)
    })
}

fn detect_kind(first_len: usize, first_byte: u8) -> ContentKind {
    if first_len == 1 && first_byte == b'>' {
        ContentKind::Fasta
    } else if first_len == 1 && first_byte == b'@' {
        ContentKind::Fastq
    } else {
        ContentKind::Generic
    }
}

fn write_generic<R: Read, W: Write>(
    input: &mut R,
    first: &[u8],
    start_offset: u64,
    writer: &mut BlockWriter<'_, W>,
) -> Result<u64, Error> {
    let mut block = Vec::new();
    try_extend_from_slice(&mut block, first)?;
    let mut total_raw = 0u64;
    let mut buf = [0u8; 64 * 1024];
    loop {
        if block.len() == BLOCK_TARGET {
            let source_offset = start_offset
                .checked_add(total_raw)
                .ok_or(Error::InvalidLayout("source offset overflow"))?;
            let block_len = block.len() as u64;
            writer.write_block(ContentKind::Generic, &mut block, source_offset)?;
            total_raw = total_raw
                .checked_add(block_len)
                .ok_or(Error::InvalidLayout("raw length overflow"))?;
            block.clear();
        }
        let remaining = BLOCK_TARGET - block.len();
        let want = remaining.min(buf.len());
        let n = input.read(&mut buf[..want])?;
        if n == 0 {
            break;
        }
        try_extend_from_slice(&mut block, &buf[..n])?;
        if block.len() >= 1024 * 1024 && block.capacity() < BLOCK_TARGET {
            let additional = BLOCK_TARGET - block.len();
            try_reserve_exact(&mut block, additional)?;
        }
    }
    if !block.is_empty() {
        let source_offset = start_offset
            .checked_add(total_raw)
            .ok_or(Error::InvalidLayout("source offset overflow"))?;
        let block_len = block.len() as u64;
        writer.write_block(ContentKind::Generic, &mut block, source_offset)?;
        total_raw = total_raw
            .checked_add(block_len)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    Ok(total_raw)
}

fn write_fasta<R: Read, W: Write>(
    input: &mut R,
    first: &[u8],
    writer: &mut BlockWriter<'_, W>,
    records: &mut Vec<RecordMeta>,
) -> Result<u64, Error> {
    let kind = ContentKind::Fasta;
    let mut reader = BufReader::new(Cursor::new(first).chain(input));
    let mut block = Vec::new();
    let mut line = Vec::new();
    let mut pending: Option<RecordMeta> = None;
    let mut read_bytes = 0u64;
    let mut flushed_bytes = 0u64;
    loop {
        let n = read_line_bounded(&mut reader, &mut line)?;
        if n == 0 {
            break;
        }
        let line_offset = read_bytes;
        if line.first() == Some(&b'>') {
            if let Some(mut record) = pending.take() {
                record.source_len = line_offset
                    .checked_sub(record.source_offset)
                    .ok_or(Error::InvalidLayout("record offset overflow"))?;
                try_push(records, record)?;
            }
            pending = Some(RecordMeta {
                source_offset: line_offset,
                source_len: 0,
                name: parse_header_name(&line, b'>')?,
            });
        }
        if !block.is_empty() && block.len() + line.len() > BLOCK_TARGET {
            let block_len = block.len() as u64;
            writer.write_block(kind, &mut block, flushed_bytes)?;
            flushed_bytes = flushed_bytes
                .checked_add(block_len)
                .ok_or(Error::InvalidLayout("raw length overflow"))?;
            block.clear();
        }
        try_extend_from_slice(&mut block, &line)?;
        read_bytes = read_bytes
            .checked_add(n as u64)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    if !block.is_empty() {
        let block_len = block.len() as u64;
        writer.write_block(kind, &mut block, flushed_bytes)?;
        flushed_bytes = flushed_bytes
            .checked_add(block_len)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    if flushed_bytes != read_bytes {
        return Err(Error::InvalidLayout("block coverage mismatch"));
    }
    if let Some(mut record) = pending.take() {
        record.source_len = read_bytes
            .checked_sub(record.source_offset)
            .ok_or(Error::InvalidLayout("record offset overflow"))?;
        try_push(records, record)?;
    }
    Ok(read_bytes)
}

enum RecordRead {
    Eof,
    Record { bytes: Vec<u8>, name: Vec<u8> },
    Malformed { consumed: Vec<u8> },
}

fn write_fastq<R: Read, W: Write>(
    input: &mut R,
    first: &[u8],
    writer: &mut BlockWriter<'_, W>,
    records: &mut Vec<RecordMeta>,
) -> Result<u64, Error> {
    let kind = ContentKind::Fastq;
    let mut reader = BufReader::new(Cursor::new(first).chain(input));
    let mut block = Vec::new();
    let mut read_bytes = 0u64;
    let mut flushed_bytes = 0u64;
    loop {
        match read_fastq_record(&mut reader)? {
            RecordRead::Eof => break,
            RecordRead::Record { bytes, name } => {
                let record_len = bytes.len() as u64;
                let record_start = read_bytes;
                if !block.is_empty() && block.len() + bytes.len() > BLOCK_TARGET {
                    let block_len = block.len() as u64;
                    writer.write_block(kind, &mut block, flushed_bytes)?;
                    flushed_bytes = flushed_bytes
                        .checked_add(block_len)
                        .ok_or(Error::InvalidLayout("raw length overflow"))?;
                    block.clear();
                }
                try_extend_from_slice(&mut block, &bytes)?;
                read_bytes = read_bytes
                    .checked_add(record_len)
                    .ok_or(Error::InvalidLayout("raw length overflow"))?;
                try_push(
                    records,
                    RecordMeta {
                        source_offset: record_start,
                        source_len: record_len,
                        name,
                    },
                )?;
            }
            RecordRead::Malformed { consumed } => {
                if !block.is_empty() {
                    let block_len = block.len() as u64;
                    writer.write_block(kind, &mut block, flushed_bytes)?;
                    flushed_bytes = flushed_bytes
                        .checked_add(block_len)
                        .ok_or(Error::InvalidLayout("raw length overflow"))?;
                    block.clear();
                }
                let mut remainder = Cursor::new(consumed).chain(&mut reader);
                let extra = write_generic(&mut remainder, &[], flushed_bytes, writer)?;
                flushed_bytes = flushed_bytes
                    .checked_add(extra)
                    .ok_or(Error::InvalidLayout("raw length overflow"))?;
                read_bytes = flushed_bytes;
                break;
            }
        }
    }
    if !block.is_empty() {
        let block_len = block.len() as u64;
        writer.write_block(kind, &mut block, flushed_bytes)?;
        flushed_bytes = flushed_bytes
            .checked_add(block_len)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    if flushed_bytes != read_bytes {
        return Err(Error::InvalidLayout("block coverage mismatch"));
    }
    Ok(read_bytes)
}

fn read_fastq_record<R: BufRead>(reader: &mut R) -> Result<RecordRead, Error> {
    let mut record = Vec::new();
    if read_line_bounded(reader, &mut record)? == 0 {
        return Ok(RecordRead::Eof);
    }
    if record.first() != Some(&b'@') {
        return Ok(RecordRead::Malformed { consumed: record });
    }
    let name = parse_header_name(&record, b'@')?;
    let mut line = Vec::new();
    let mut seq_total = 0u64;
    loop {
        if read_line_bounded(reader, &mut line)? == 0 {
            return Ok(RecordRead::Malformed { consumed: record });
        }
        extend_record(&mut record, &line)?;
        if matches!(line.first(), Some(b'+' | b'-')) {
            break;
        }
        seq_total = seq_total
            .checked_add(line_content_len(&line) as u64)
            .ok_or(Error::InvalidLayout("sequence length overflow"))?;
    }
    let mut qual_total = 0u64;
    loop {
        if read_line_bounded(reader, &mut line)? == 0 {
            return Ok(RecordRead::Malformed { consumed: record });
        }
        extend_record(&mut record, &line)?;
        qual_total = qual_total
            .checked_add(line_content_len(&line) as u64)
            .ok_or(Error::InvalidLayout("quality length overflow"))?;
        if qual_total > seq_total {
            return Ok(RecordRead::Malformed { consumed: record });
        }
        if qual_total == seq_total {
            break;
        }
    }
    Ok(RecordRead::Record {
        bytes: record,
        name,
    })
}

fn extend_record(record: &mut Vec<u8>, line: &[u8]) -> Result<(), Error> {
    let next = record
        .len()
        .checked_add(line.len())
        .ok_or(Error::InvalidLayout("FASTQ record exceeds resource limit"))?;
    if next > MAX_FASTQ_RECORD_BYTES {
        return Err(Error::InvalidLayout("FASTQ record exceeds resource limit"));
    }
    try_reserve_exact(record, line.len())?;
    try_extend_from_slice(record, line)?;
    Ok(())
}

fn read_line_bounded<R: BufRead>(reader: &mut R, line: &mut Vec<u8>) -> Result<usize, Error> {
    line.clear();
    let mut total = 0usize;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        let newline = available.iter().position(|&byte| byte == b'\n');
        let take = match newline {
            Some(index) => index + 1,
            None => available.len(),
        };
        let next = total
            .checked_add(take)
            .ok_or(Error::InvalidLayout("input line exceeds resource limit"))?;
        if next > MAX_LINE_BYTES {
            return Err(Error::InvalidLayout("input line exceeds resource limit"));
        }
        try_extend_from_slice(line, &available[..take])?;
        reader.consume(take);
        total = next;
        if newline.is_some() {
            return Ok(total);
        }
    }
}

fn line_content_len(line: &[u8]) -> usize {
    if line.ends_with(b"\r\n") {
        line.len() - 2
    } else if line.ends_with(b"\n") {
        line.len() - 1
    } else {
        line.len()
    }
}

fn parse_header_name(line: &[u8], marker: u8) -> Result<Vec<u8>, Error> {
    let mut name = Vec::new();
    if line.first() != Some(&marker) {
        return Ok(name);
    }
    for &byte in line.iter().skip(1) {
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            break;
        }
        try_push_byte(&mut name, byte)?;
    }
    Ok(name)
}
