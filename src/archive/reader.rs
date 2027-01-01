use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::codec;
use crate::error::Error;
use crate::format::{
    BLOCK_ENTRY_LEN, BlockEntry, ContentKind, FOOTER_LEN, Footer, HEADER_LEN, Header,
    MIN_ARCHIVE_LEN, RecordMeta, decode_block_entry, decode_footer, metadata_crc32c, parse_header,
    parse_record_index,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selector<'a> {
    Name(&'a [u8]),
    Ordinal(u64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifyReport {
    pub original_len: u64,
    pub block_count: u64,
    pub record_count: u64,
    pub digest: [u8; 32],
}

pub struct Archive {
    file: File,
    file_len: u64,
    header: Header,
    entries: Vec<BlockEntry>,
    data_offsets: Vec<u64>,
    records: Vec<RecordMeta>,
    footer: Footer,
}

impl Archive {
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self, Error> {
        let mut file = File::open(path)?;
        let file_len = file.metadata()?.len();
        if file_len < MIN_ARCHIVE_LEN as u64 {
            return Err(Error::Truncated);
        }
        let footer_offset = file_len - FOOTER_LEN as u64;
        let mut footer_bytes = [0u8; FOOTER_LEN];
        read_at(&mut file, footer_offset, &mut footer_bytes)?;
        let footer = decode_footer(&footer_bytes)?;

        let table_len = footer
            .block_count
            .checked_mul(BLOCK_ENTRY_LEN as u64)
            .ok_or(Error::InvalidLayout("block table size overflow"))?;
        if footer.block_table_offset < HEADER_LEN as u64 {
            return Err(Error::InvalidLayout("block table overlaps header"));
        }
        let expected_index_offset = footer
            .block_table_offset
            .checked_add(table_len)
            .ok_or(Error::InvalidLayout("block table offset overflow"))?;
        if expected_index_offset != footer.record_index_offset {
            return Err(Error::InvalidLayout(
                "record index offset does not follow block table",
            ));
        }
        if footer.record_index_offset > footer_offset {
            return Err(Error::InvalidLayout("record index extends past footer"));
        }
        let index_len = footer_offset - footer.record_index_offset;
        let table_len_usize = usize::try_from(table_len)
            .map_err(|_| Error::InvalidLayout("block table too large"))?;
        let index_len_usize = usize::try_from(index_len)
            .map_err(|_| Error::InvalidLayout("record index too large"))?;

        let mut header_bytes = [0u8; HEADER_LEN];
        read_at(&mut file, 0, &mut header_bytes)?;
        let mut table_bytes = vec![0u8; table_len_usize];
        read_at(&mut file, footer.block_table_offset, &mut table_bytes)?;
        let mut index_bytes = vec![0u8; index_len_usize];
        read_at(&mut file, footer.record_index_offset, &mut index_bytes)?;

        let computed_crc = metadata_crc32c(
            &header_bytes,
            &table_bytes,
            &index_bytes,
            &footer_bytes[12..FOOTER_LEN],
        );
        if computed_crc != footer.metadata_crc32c {
            return Err(Error::CorruptMetadata);
        }

        let header = parse_header(&header_bytes)?;
        let mut entries = Vec::with_capacity(table_len_usize / BLOCK_ENTRY_LEN);
        let mut data_offsets = Vec::with_capacity(table_len_usize / BLOCK_ENTRY_LEN);
        let mut expected_source = 0u64;
        let mut expected_data = HEADER_LEN as u64;
        let (chunks, remainder) = table_bytes.as_chunks::<BLOCK_ENTRY_LEN>();
        if !remainder.is_empty() {
            return Err(Error::InvalidLayout("block entry size mismatch"));
        }
        for chunk in chunks {
            let entry = decode_block_entry(*chunk);
            if entry.raw_len == 0 {
                return Err(Error::InvalidLayout("block raw length must be positive"));
            }
            if entry.stored_len == 0 {
                return Err(Error::InvalidLayout("block stored length must be positive"));
            }
            if entry.source_offset != expected_source {
                return Err(Error::InvalidLayout(
                    "block source offsets are not contiguous",
                ));
            }
            codec::validate_codec_id(entry.codec_id, header.content_kind)?;
            data_offsets.push(expected_data);
            expected_data = expected_data
                .checked_add(entry.stored_len)
                .ok_or(Error::InvalidLayout("block data offset overflow"))?;
            expected_source = expected_source
                .checked_add(entry.raw_len)
                .ok_or(Error::InvalidLayout("source offset overflow"))?;
            entries.push(entry);
        }
        if expected_data != footer.block_table_offset {
            return Err(Error::InvalidLayout(
                "block data does not reach block table",
            ));
        }
        if expected_source != footer.original_len {
            return Err(Error::InvalidLayout(
                "block lengths do not match original length",
            ));
        }
        if footer.block_count == 0 && (footer.original_len != 0 || footer.record_count != 0) {
            return Err(Error::InvalidLayout("empty archive has data"));
        }
        let records = parse_record_index(&index_bytes, footer.record_count, footer.original_len)?;
        if header.content_kind == ContentKind::Generic && !records.is_empty() {
            return Err(Error::InvalidLayout("generic archive has records"));
        }
        Ok(Archive {
            file,
            file_len,
            header,
            entries,
            data_offsets,
            records,
            footer,
        })
    }

    pub fn content_kind(&self) -> ContentKind {
        self.header.content_kind
    }

    pub fn original_len(&self) -> u64 {
        self.footer.original_len
    }

    pub fn archive_len(&self) -> u64 {
        self.file_len
    }

    pub fn block_count(&self) -> usize {
        self.entries.len()
    }

    pub fn record_count(&self) -> usize {
        self.records.len()
    }

    pub fn digest(&self) -> [u8; 32] {
        self.footer.digest
    }

    pub fn records(&self) -> impl Iterator<Item = RecordMeta> + '_ {
        self.records.iter().cloned()
    }

    pub fn verify(&mut self) -> Result<VerifyReport, Error> {
        let mut scanner = match self.header.content_kind {
            ContentKind::Fasta => Some(StreamScanner::Fasta(FastaScanner::new())),
            ContentKind::Fastq => Some(StreamScanner::Fastq(FastqScanner::new())),
            ContentKind::Generic => None,
        };
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        for index in 0..self.entries.len() {
            let entry = self.entries[index];
            let stored = self.read_stored(index)?;
            let mut block_bytes = 0u64;
            decode_checked_to(&entry, &stored, index as u64, &mut |chunk| {
                block_bytes = block_bytes
                    .checked_add(chunk.len() as u64)
                    .ok_or(Error::InvalidLayout("length overflow"))?;
                hasher.update(chunk);
                if let Some(scanner) = scanner.as_mut() {
                    scanner.feed(chunk);
                }
                Ok(())
            })?;
            if block_bytes != entry.raw_len {
                return Err(Error::CorruptBlock {
                    block: index as u64,
                    reason: "decoded length mismatch",
                });
            }
            total = total
                .checked_add(entry.raw_len)
                .ok_or(Error::InvalidLayout("length overflow"))?;
        }
        if total != self.footer.original_len {
            return Err(Error::InvalidLayout(
                "decoded length does not match original length",
            ));
        }
        let digest = *hasher.finalize().as_bytes();
        if digest != self.footer.digest {
            return Err(Error::DigestMismatch);
        }
        if let Some(scanner) = scanner {
            let scanned = scanner.finish(self.footer.original_len);
            if scanned != self.records {
                return Err(Error::RecordIndexMismatch(
                    "record index does not match content",
                ));
            }
        }
        Ok(VerifyReport {
            original_len: self.footer.original_len,
            block_count: self.entries.len() as u64,
            record_count: self.records.len() as u64,
            digest,
        })
    }

    pub fn read_record(&mut self, selector: Selector<'_>) -> Result<Vec<u8>, Error> {
        let index = match selector {
            Selector::Ordinal(ordinal) => usize::try_from(ordinal)
                .ok()
                .filter(|&value| value < self.records.len())
                .ok_or(Error::RecordNotFound)?,
            Selector::Name(name) => self
                .records
                .iter()
                .position(|record| record.name == name)
                .ok_or(Error::RecordNotFound)?,
        };
        let record = self.records[index].clone();
        let record_end = record
            .source_offset
            .checked_add(record.source_len)
            .ok_or(Error::InvalidLayout("record bounds overflow"))?;
        let capacity = usize::try_from(record.source_len)
            .map_err(|_| Error::InvalidLayout("record too large"))?;
        let mut out = Vec::new();
        out.try_reserve_exact(capacity)
            .map_err(|_| Error::InvalidLayout("record too large"))?;
        for block_index in 0..self.entries.len() {
            let entry = self.entries[block_index];
            let block_end = entry
                .source_offset
                .checked_add(entry.raw_len)
                .ok_or(Error::InvalidLayout("block bounds overflow"))?;
            let overlap_start = entry.source_offset.max(record.source_offset);
            let overlap_end = block_end.min(record_end);
            if overlap_start >= overlap_end {
                continue;
            }
            let stored = self.read_stored(block_index)?;
            let local_start = overlap_start - entry.source_offset;
            let local_end = overlap_end - entry.source_offset;
            let mut block_pos = 0u64;
            decode_checked_to(&entry, &stored, block_index as u64, &mut |chunk| {
                let chunk_end = block_pos
                    .checked_add(chunk.len() as u64)
                    .ok_or(Error::InvalidLayout("length overflow"))?;
                let take_start = block_pos.max(local_start);
                let take_end = chunk_end.min(local_end);
                if take_start < take_end {
                    let start = usize::try_from(take_start - block_pos)
                        .map_err(|_| Error::InvalidLayout("offset too large"))?;
                    let end = usize::try_from(take_end - block_pos)
                        .map_err(|_| Error::InvalidLayout("offset too large"))?;
                    let slice = chunk.get(start..end).ok_or(Error::CorruptBlock {
                        block: block_index as u64,
                        reason: "block shorter than raw length",
                    })?;
                    out.try_reserve(slice.len())
                        .map_err(|_| Error::InvalidLayout("record too large"))?;
                    out.extend_from_slice(slice);
                }
                block_pos = chunk_end;
                Ok(())
            })?;
            if block_pos != entry.raw_len {
                return Err(Error::CorruptBlock {
                    block: block_index as u64,
                    reason: "decoded length mismatch",
                });
            }
        }
        if out.len() as u64 != record.source_len {
            return Err(Error::RecordIndexMismatch(
                "record range not covered by blocks",
            ));
        }
        Ok(out)
    }

    pub fn decompress_to<W: Write>(&mut self, writer: &mut W) -> Result<(), Error> {
        let mut hasher = blake3::Hasher::new();
        let mut total = 0u64;
        for index in 0..self.entries.len() {
            let entry = self.entries[index];
            let stored = self.read_stored(index)?;
            let mut block_bytes = 0u64;
            decode_checked_to(&entry, &stored, index as u64, &mut |chunk| {
                block_bytes = block_bytes
                    .checked_add(chunk.len() as u64)
                    .ok_or(Error::InvalidLayout("length overflow"))?;
                writer.write_all(chunk)?;
                hasher.update(chunk);
                Ok(())
            })?;
            if block_bytes != entry.raw_len {
                return Err(Error::CorruptBlock {
                    block: index as u64,
                    reason: "decoded length mismatch",
                });
            }
            total = total
                .checked_add(entry.raw_len)
                .ok_or(Error::InvalidLayout("length overflow"))?;
        }
        if total != self.footer.original_len {
            return Err(Error::InvalidLayout(
                "decoded length does not match original length",
            ));
        }
        if *hasher.finalize().as_bytes() != self.footer.digest {
            return Err(Error::DigestMismatch);
        }
        Ok(())
    }

    fn read_stored(&mut self, index: usize) -> Result<Vec<u8>, Error> {
        let entry = self.entries[index];
        let len = usize::try_from(entry.stored_len)
            .map_err(|_| Error::InvalidLayout("block too large"))?;
        let mut stored = Vec::new();
        stored
            .try_reserve_exact(len)
            .map_err(|_| Error::InvalidLayout("block too large"))?;
        stored.resize(len, 0);
        read_at(&mut self.file, self.data_offsets[index], &mut stored)?;
        Ok(stored)
    }
}

fn decode_checked_to(
    entry: &BlockEntry,
    stored: &[u8],
    block: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    if crc32c::crc32c(stored) != entry.crc32c {
        return Err(Error::CorruptBlock {
            block,
            reason: "crc32c mismatch",
        });
    }
    codec::decode_block_to(entry.codec_id, stored, entry.raw_len, block, sink)
}

fn read_at(file: &mut File, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(buf).map_err(|err| match err.kind() {
        std::io::ErrorKind::UnexpectedEof => Error::Truncated,
        _ => Error::Io(err),
    })
}

enum StreamScanner {
    Fasta(FastaScanner),
    Fastq(FastqScanner),
}

impl StreamScanner {
    fn feed(&mut self, bytes: &[u8]) {
        match self {
            StreamScanner::Fasta(scanner) => scanner.feed(bytes),
            StreamScanner::Fastq(scanner) => scanner.feed(bytes),
        }
    }

    fn finish(self, original_len: u64) -> Vec<RecordMeta> {
        match self {
            StreamScanner::Fasta(scanner) => scanner.finish(original_len),
            StreamScanner::Fastq(scanner) => scanner.finish(original_len),
        }
    }
}

struct PendingRecord {
    start: u64,
    name: Vec<u8>,
    name_done: bool,
}

struct FastaScanner {
    offset: u64,
    at_line_start: bool,
    pending: Option<PendingRecord>,
    records: Vec<RecordMeta>,
}

impl FastaScanner {
    fn new() -> Self {
        FastaScanner {
            offset: 0,
            at_line_start: true,
            pending: None,
            records: Vec::new(),
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            let byte_offset = self.offset;
            if self.at_line_start && byte == b'>' {
                if let Some(record) = self.pending.take() {
                    self.records.push(RecordMeta {
                        source_offset: record.start,
                        source_len: byte_offset - record.start,
                        name: record.name,
                    });
                }
                self.pending = Some(PendingRecord {
                    start: byte_offset,
                    name: Vec::new(),
                    name_done: false,
                });
            } else if let Some(record) = self.pending.as_mut()
                && !record.name_done
            {
                if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                    record.name_done = true;
                } else {
                    record.name.push(byte);
                }
            }
            self.at_line_start = byte == b'\n';
            self.offset += 1;
        }
    }

    fn finish(self, original_len: u64) -> Vec<RecordMeta> {
        let mut records = self.records;
        if let Some(record) = self.pending {
            records.push(RecordMeta {
                source_offset: record.start,
                source_len: original_len.saturating_sub(record.start),
                name: record.name,
            });
        }
        records
    }
}

enum FastqPhase {
    Header,
    Sequence,
    Quality,
}

struct FastqScanner {
    offset: u64,
    line: Vec<u8>,
    line_start: u64,
    phase: FastqPhase,
    record_start: u64,
    name: Vec<u8>,
    seq_len: u64,
    qual_len: u64,
    records: Vec<RecordMeta>,
    failed: bool,
}

impl FastqScanner {
    fn new() -> Self {
        FastqScanner {
            offset: 0,
            line: Vec::new(),
            line_start: 0,
            phase: FastqPhase::Header,
            record_start: 0,
            name: Vec::new(),
            seq_len: 0,
            qual_len: 0,
            records: Vec::new(),
            failed: false,
        }
    }

    fn feed(&mut self, bytes: &[u8]) {
        if self.failed {
            return;
        }
        for &byte in bytes {
            if byte == b'\n' {
                let mut line = std::mem::take(&mut self.line);
                line.push(b'\n');
                let line_end = self.offset + 1;
                if !self.failed {
                    self.process_line(&line, line_end);
                }
                line.clear();
                self.line = line;
                self.offset = line_end;
                self.line_start = line_end;
            } else {
                self.line.push(byte);
                self.offset += 1;
            }
        }
    }

    fn process_line(&mut self, line: &[u8], line_end: u64) {
        let content_len = if line.ends_with(b"\r\n") {
            line.len() - 2
        } else if line.ends_with(b"\n") {
            line.len() - 1
        } else {
            line.len()
        };
        match self.phase {
            FastqPhase::Header => {
                if line.first() != Some(&b'@') {
                    self.failed = true;
                    return;
                }
                self.record_start = self.line_start;
                self.name.clear();
                let mut name_done = false;
                for &byte in line.iter().skip(1) {
                    if !name_done {
                        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
                            name_done = true;
                        } else {
                            self.name.push(byte);
                        }
                    }
                }
                self.seq_len = 0;
                self.qual_len = 0;
                self.phase = FastqPhase::Sequence;
            }
            FastqPhase::Sequence => {
                if matches!(line.first(), Some(b'+' | b'-')) {
                    self.phase = FastqPhase::Quality;
                    self.qual_len = 0;
                    return;
                }
                self.seq_len = match self.seq_len.checked_add(content_len as u64) {
                    Some(value) => value,
                    None => {
                        self.failed = true;
                        return;
                    }
                };
            }
            FastqPhase::Quality => {
                self.qual_len = match self.qual_len.checked_add(content_len as u64) {
                    Some(value) => value,
                    None => {
                        self.failed = true;
                        return;
                    }
                };
                if self.qual_len > self.seq_len {
                    self.failed = true;
                    return;
                }
                if self.qual_len == self.seq_len {
                    let source_len = match line_end.checked_sub(self.record_start) {
                        Some(value) => value,
                        None => {
                            self.failed = true;
                            return;
                        }
                    };
                    self.records.push(RecordMeta {
                        source_offset: self.record_start,
                        source_len,
                        name: std::mem::take(&mut self.name),
                    });
                    self.phase = FastqPhase::Header;
                }
            }
        }
    }

    fn finish(mut self, original_len: u64) -> Vec<RecordMeta> {
        if !self.failed && !self.line.is_empty() {
            let line = std::mem::take(&mut self.line);
            self.process_line(&line, original_len);
        }
        self.records
    }
}
