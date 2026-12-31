use std::io::{BufRead, BufReader, Cursor, Read, Write};

use crate::archive::reader::Archive;
use crate::codec;
use crate::error::Error;
use crate::format::{
    BLOCK_ENTRY_LEN, BLOCK_TARGET, BlockEntry, ContentKind, FOOTER_LEN, Footer, HEADER_LEN, Header,
    RecordMeta, encode_block_entry, encode_footer, encode_header, encode_record_entry,
    metadata_crc32c,
};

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
        let mut first = [0u8; 1];
        let first_len = input.read(&mut first)?;
        let content_kind = match options.content_kind {
            Some(kind) => kind,
            None => detect_kind(first_len, first[0]),
        };
        let header_bytes = encode_header(Header { content_kind });
        output.write_all(&header_bytes)?;

        let mut hasher = blake3::Hasher::new();
        let mut entries = Vec::new();
        let mut records = Vec::new();
        let mut total_stored = 0u64;
        let total_raw = match content_kind {
            ContentKind::Generic => write_generic(
                &mut input,
                first[..first_len].as_ref(),
                0,
                &mut output,
                &mut entries,
                &mut hasher,
                &mut total_stored,
            )?,
            ContentKind::Fasta => write_fasta(
                &mut input,
                first[..first_len].as_ref(),
                &mut output,
                &mut entries,
                &mut records,
                &mut hasher,
                &mut total_stored,
            )?,
            ContentKind::Fastq => write_fastq(
                &mut input,
                first[..first_len].as_ref(),
                &mut output,
                &mut entries,
                &mut records,
                &mut hasher,
                &mut total_stored,
            )?,
        };

        let block_table_offset = (HEADER_LEN as u64)
            .checked_add(total_stored)
            .ok_or(Error::InvalidLayout("block table offset overflow"))?;
        let mut table_bytes = Vec::with_capacity(entries.len().saturating_mul(BLOCK_ENTRY_LEN));
        for entry in &entries {
            table_bytes.extend_from_slice(&encode_block_entry(entry));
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
    output: &mut W,
    entries: &mut Vec<BlockEntry>,
    hasher: &mut blake3::Hasher,
    total_stored: &mut u64,
) -> Result<u64, Error> {
    let mut block = Vec::with_capacity(BLOCK_TARGET);
    block.extend_from_slice(first);
    let mut total_raw = 0u64;
    loop {
        if block.len() == BLOCK_TARGET {
            let source_offset = start_offset
                .checked_add(total_raw)
                .ok_or(Error::InvalidLayout("source offset overflow"))?;
            write_raw_block(output, &block, source_offset, entries, hasher, total_stored)?;
            total_raw = total_raw
                .checked_add(block.len() as u64)
                .ok_or(Error::InvalidLayout("raw length overflow"))?;
            block.clear();
        }
        let old_len = block.len();
        block.resize(BLOCK_TARGET, 0);
        let n = input.read(&mut block[old_len..BLOCK_TARGET])?;
        block.truncate(old_len + n);
        if n == 0 {
            break;
        }
    }
    if !block.is_empty() {
        let source_offset = start_offset
            .checked_add(total_raw)
            .ok_or(Error::InvalidLayout("source offset overflow"))?;
        write_raw_block(output, &block, source_offset, entries, hasher, total_stored)?;
        total_raw = total_raw
            .checked_add(block.len() as u64)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    Ok(total_raw)
}

fn write_raw_block<W: Write>(
    output: &mut W,
    raw: &[u8],
    source_offset: u64,
    entries: &mut Vec<BlockEntry>,
    hasher: &mut blake3::Hasher,
    total_stored: &mut u64,
) -> Result<(), Error> {
    hasher.update(raw);
    let len = raw.len() as u64;
    let entry = BlockEntry {
        source_offset,
        raw_len: len,
        stored_len: len,
        crc32c: crc32c::crc32c(raw),
        codec_id: codec::CODEC_RAW,
    };
    output.write_all(raw)?;
    *total_stored = total_stored
        .checked_add(len)
        .ok_or(Error::InvalidLayout("stored length overflow"))?;
    entries.push(entry);
    Ok(())
}

fn write_block<W: Write>(
    kind: ContentKind,
    output: &mut W,
    raw: &[u8],
    source_offset: u64,
    entries: &mut Vec<BlockEntry>,
    hasher: &mut blake3::Hasher,
    total_stored: &mut u64,
) -> Result<(), Error> {
    hasher.update(raw);
    let (codec_id, stored) = codec::encode_block(kind, raw);
    let raw_len = raw.len() as u64;
    let stored_len = stored.len() as u64;
    let entry = BlockEntry {
        source_offset,
        raw_len,
        stored_len,
        crc32c: crc32c::crc32c(&stored),
        codec_id,
    };
    output.write_all(&stored)?;
    *total_stored = total_stored
        .checked_add(stored_len)
        .ok_or(Error::InvalidLayout("stored length overflow"))?;
    entries.push(entry);
    Ok(())
}

fn write_fasta<R: Read, W: Write>(
    input: &mut R,
    first: &[u8],
    output: &mut W,
    entries: &mut Vec<BlockEntry>,
    records: &mut Vec<RecordMeta>,
    hasher: &mut blake3::Hasher,
    total_stored: &mut u64,
) -> Result<u64, Error> {
    let kind = ContentKind::Fasta;
    let mut reader = BufReader::new(Cursor::new(first.to_vec()).chain(input));
    let mut block = Vec::new();
    let mut line = Vec::new();
    let mut pending: Option<RecordMeta> = None;
    let mut read_bytes = 0u64;
    let mut flushed_bytes = 0u64;
    loop {
        line.clear();
        let n = reader.read_until(b'\n', &mut line)?;
        if n == 0 {
            break;
        }
        let line_offset = read_bytes;
        if line.first() == Some(&b'>') {
            if let Some(mut record) = pending.take() {
                record.source_len = line_offset
                    .checked_sub(record.source_offset)
                    .ok_or(Error::InvalidLayout("record offset overflow"))?;
                records.push(record);
            }
            pending = Some(RecordMeta {
                source_offset: line_offset,
                source_len: 0,
                name: parse_header_name(&line, b'>'),
            });
        }
        if !block.is_empty() && block.len() + line.len() > BLOCK_TARGET {
            write_block(
                kind,
                output,
                &block,
                flushed_bytes,
                entries,
                hasher,
                total_stored,
            )?;
            flushed_bytes = flushed_bytes
                .checked_add(block.len() as u64)
                .ok_or(Error::InvalidLayout("raw length overflow"))?;
            block.clear();
        }
        block.extend_from_slice(&line);
        read_bytes = read_bytes
            .checked_add(n as u64)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    if !block.is_empty() {
        write_block(
            kind,
            output,
            &block,
            flushed_bytes,
            entries,
            hasher,
            total_stored,
        )?;
        flushed_bytes = flushed_bytes
            .checked_add(block.len() as u64)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    if flushed_bytes != read_bytes {
        return Err(Error::InvalidLayout("block coverage mismatch"));
    }
    if let Some(mut record) = pending.take() {
        record.source_len = read_bytes
            .checked_sub(record.source_offset)
            .ok_or(Error::InvalidLayout("record offset overflow"))?;
        records.push(record);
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
    output: &mut W,
    entries: &mut Vec<BlockEntry>,
    records: &mut Vec<RecordMeta>,
    hasher: &mut blake3::Hasher,
    total_stored: &mut u64,
) -> Result<u64, Error> {
    let kind = ContentKind::Fastq;
    let mut reader = BufReader::new(Cursor::new(first.to_vec()).chain(input));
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
                    write_block(
                        kind,
                        output,
                        &block,
                        flushed_bytes,
                        entries,
                        hasher,
                        total_stored,
                    )?;
                    flushed_bytes = flushed_bytes
                        .checked_add(block.len() as u64)
                        .ok_or(Error::InvalidLayout("raw length overflow"))?;
                    block.clear();
                }
                block.extend_from_slice(&bytes);
                read_bytes = read_bytes
                    .checked_add(record_len)
                    .ok_or(Error::InvalidLayout("raw length overflow"))?;
                records.push(RecordMeta {
                    source_offset: record_start,
                    source_len: record_len,
                    name,
                });
            }
            RecordRead::Malformed { consumed } => {
                if !block.is_empty() {
                    write_block(
                        kind,
                        output,
                        &block,
                        flushed_bytes,
                        entries,
                        hasher,
                        total_stored,
                    )?;
                    flushed_bytes = flushed_bytes
                        .checked_add(block.len() as u64)
                        .ok_or(Error::InvalidLayout("raw length overflow"))?;
                    block.clear();
                }
                let mut remainder = Cursor::new(consumed).chain(&mut reader);
                let extra = write_generic(
                    &mut remainder,
                    &[],
                    flushed_bytes,
                    output,
                    entries,
                    hasher,
                    total_stored,
                )?;
                flushed_bytes = flushed_bytes
                    .checked_add(extra)
                    .ok_or(Error::InvalidLayout("raw length overflow"))?;
                read_bytes = flushed_bytes;
                break;
            }
        }
    }
    if !block.is_empty() {
        write_block(
            kind,
            output,
            &block,
            flushed_bytes,
            entries,
            hasher,
            total_stored,
        )?;
        flushed_bytes = flushed_bytes
            .checked_add(block.len() as u64)
            .ok_or(Error::InvalidLayout("raw length overflow"))?;
    }
    if flushed_bytes != read_bytes {
        return Err(Error::InvalidLayout("block coverage mismatch"));
    }
    Ok(read_bytes)
}

fn read_fastq_record<R: BufRead>(reader: &mut R) -> Result<RecordRead, Error> {
    let mut header = Vec::new();
    if reader.read_until(b'\n', &mut header)? == 0 {
        return Ok(RecordRead::Eof);
    }
    if header.first() != Some(&b'@') {
        return Ok(RecordRead::Malformed { consumed: header });
    }
    let name = parse_header_name(&header, b'@');
    let mut record = header;
    let mut line = Vec::new();
    let mut seq_total = 0u64;
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(RecordRead::Malformed { consumed: record });
        }
        record.extend_from_slice(&line);
        if matches!(line.first(), Some(b'+' | b'-')) {
            break;
        }
        seq_total = seq_total
            .checked_add(line_content_len(&line) as u64)
            .ok_or(Error::InvalidLayout("sequence length overflow"))?;
    }
    let mut qual_total = 0u64;
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(RecordRead::Malformed { consumed: record });
        }
        record.extend_from_slice(&line);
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

fn line_content_len(line: &[u8]) -> usize {
    if line.ends_with(b"\r\n") {
        line.len() - 2
    } else if line.ends_with(b"\n") {
        line.len() - 1
    } else {
        line.len()
    }
}

fn parse_header_name(line: &[u8], marker: u8) -> Vec<u8> {
    let mut name = Vec::new();
    if line.first() != Some(&marker) {
        return name;
    }
    for &byte in line.iter().skip(1) {
        if matches!(byte, b' ' | b'\t' | b'\r' | b'\n') {
            break;
        }
        name.push(byte);
    }
    name
}
