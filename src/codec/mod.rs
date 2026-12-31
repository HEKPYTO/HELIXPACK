use std::borrow::Cow;

use crate::error::Error;
use crate::format::{ContentKind, decode_varint, encode_varint};

pub const CODEC_RAW: u32 = 0;
pub const CODEC_FASTA_STREAM_V1: u32 = 1;
pub const CODEC_FASTQ_STREAM_V1: u32 = 2;

const OP_HEADER: u8 = 0x01;
const OP_SEQ_RUN: u8 = 0x02;
const TERM_NONE: u8 = 0;
const TERM_LF: u8 = 1;
const TERM_CRLF: u8 = 2;

pub fn validate_codec_id(codec_id: u32, is_fasta: bool) -> Result<(), Error> {
    match codec_id {
        CODEC_RAW => Ok(()),
        CODEC_FASTA_STREAM_V1 if is_fasta => Ok(()),
        CODEC_FASTA_STREAM_V1 => Err(Error::InvalidLayout(
            "FASTA stream codec used with non-FASTA content",
        )),
        other => Err(Error::UnsupportedCodec(other)),
    }
}

pub fn encode_block<'a>(kind: ContentKind, raw: &'a [u8]) -> (u32, Cow<'a, [u8]>) {
    if kind == ContentKind::Fasta {
        let encoded = encode_fasta_v1(raw);
        if encoded.len() < raw.len() {
            return (CODEC_FASTA_STREAM_V1, Cow::Owned(encoded));
        }
    }
    (CODEC_RAW, Cow::Borrowed(raw))
}

pub fn decode_block<'a>(
    codec_id: u32,
    stored: &'a [u8],
    raw_len: u64,
    block_index: u64,
) -> Result<Cow<'a, [u8]>, Error> {
    match codec_id {
        CODEC_RAW => {
            if stored.len() as u64 != raw_len {
                return Err(block_error(block_index, "raw block length mismatch"));
            }
            Ok(Cow::Borrowed(stored))
        }
        CODEC_FASTA_STREAM_V1 => {
            let decoded = decode_fasta_v1(stored, raw_len, block_index)?;
            Ok(Cow::Owned(decoded))
        }
        CODEC_FASTQ_STREAM_V1 => Err(Error::UnsupportedCodec(CODEC_FASTQ_STREAM_V1)),
        other => Err(Error::UnsupportedCodec(other)),
    }
}

fn encode_fasta_v1(raw: &[u8]) -> Vec<u8> {
    let (t_count, u_count) = count_rna_markers(raw);
    let alphabet = if u_count > t_count { 1u8 } else { 0u8 };

    let mut seq_stream = Vec::new();
    let mut exceptions = Vec::new();
    let mut fmt_stream = Vec::new();
    let mut packer = BasePacker::new();
    let mut pending_delta = 0u64;
    let mut run: Option<SeqRun> = None;

    let mut position = 0usize;
    while position < raw.len() {
        let line_end = find_line_end(raw, position);
        let line = &raw[position..line_end];
        if line.first() == Some(&b'>') {
            flush_run(&mut fmt_stream, &mut run);
            fmt_stream.push(OP_HEADER);
            encode_varint(line.len() as u64, &mut fmt_stream);
            fmt_stream.extend_from_slice(line);
        } else {
            let (content_len, term) = split_terminator(line);
            let content = &line[..content_len];
            if let Some(active) = run.as_mut()
                && active.content_len == content_len
                && active.term == term
            {
                active.repeat += 1;
            } else {
                flush_run(&mut fmt_stream, &mut run);
                run = Some(SeqRun {
                    content_len,
                    term,
                    repeat: 1,
                });
            }
            for &byte in content {
                if let Some(code) = canonical_code(alphabet, byte) {
                    packer.push(code, &mut seq_stream);
                    pending_delta += 1;
                } else {
                    encode_varint(pending_delta, &mut exceptions);
                    exceptions.push(byte);
                    pending_delta = 0;
                }
            }
        }
        position = line_end;
    }
    flush_run(&mut fmt_stream, &mut run);
    packer.finish(&mut seq_stream);

    let mut payload =
        Vec::with_capacity(seq_stream.len() + exceptions.len() + fmt_stream.len() + 24);
    payload.push(alphabet);
    encode_varint(seq_stream.len() as u64, &mut payload);
    encode_varint(exceptions.len() as u64, &mut payload);
    encode_varint(fmt_stream.len() as u64, &mut payload);
    payload.extend_from_slice(&seq_stream);
    payload.extend_from_slice(&exceptions);
    payload.extend_from_slice(&fmt_stream);
    payload
}

fn decode_fasta_v1(stored: &[u8], raw_len: u64, block_index: u64) -> Result<Vec<u8>, Error> {
    let first = stored
        .first()
        .copied()
        .ok_or_else(|| block_error(block_index, "empty codec payload"))?;
    if first > 1 {
        return Err(block_error(block_index, "invalid alphabet"));
    }
    let alphabet = first;
    let mut cursor = 1usize;
    let seq_len = read_varint(stored, &mut cursor, block_index)?;
    let exc_len = read_varint(stored, &mut cursor, block_index)?;
    let fmt_len = read_varint(stored, &mut cursor, block_index)?;
    let seq_len = to_usize(seq_len, block_index)?;
    let exc_len = to_usize(exc_len, block_index)?;
    let fmt_len = to_usize(fmt_len, block_index)?;
    let seq_end = cursor
        .checked_add(seq_len)
        .ok_or_else(|| block_error(block_index, "sequence stream length overflow"))?;
    let exc_end = seq_end
        .checked_add(exc_len)
        .ok_or_else(|| block_error(block_index, "exception stream length overflow"))?;
    let fmt_end = exc_end
        .checked_add(fmt_len)
        .ok_or_else(|| block_error(block_index, "formatting stream length overflow"))?;
    if fmt_end != stored.len() {
        return Err(block_error(block_index, "payload length mismatch"));
    }
    let seq_stream = &stored[cursor..seq_end];
    let exc_stream = &stored[seq_end..exc_end];
    let fmt_stream = &stored[exc_end..fmt_end];

    let layout = validate_formatting(fmt_stream, raw_len, block_index)?;
    let total_content = layout.total_content;
    let exceptions = parse_exceptions(exc_stream, total_content, alphabet, block_index)?;
    let exc_count = exceptions.len() as u64;
    if exc_count > total_content {
        return Err(block_error(
            block_index,
            "exception count exceeds content length",
        ));
    }
    let canonical_count = total_content - exc_count;
    let expected_seq_len = canonical_count
        .checked_add(3)
        .ok_or_else(|| block_error(block_index, "sequence length overflow"))?
        / 4;
    if expected_seq_len != seq_stream.len() as u64 {
        return Err(block_error(block_index, "sequence stream length mismatch"));
    }
    let used_bits = canonical_count % 4;
    if used_bits != 0 {
        let last = seq_stream
            .last()
            .copied()
            .ok_or_else(|| block_error(block_index, "missing sequence padding byte"))?;
        if last >> (used_bits * 2) != 0 {
            return Err(block_error(block_index, "nonzero sequence padding bits"));
        }
    }

    let raw_capacity = to_usize(raw_len, block_index)?;
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(raw_capacity)
        .map_err(|_| block_error(block_index, "decoded length overflow"))?;
    let mut fmt_cursor = 0usize;
    let mut content_index = 0u64;
    let mut canonical_index = 0u64;
    let mut exc_index = 0usize;
    while fmt_cursor < fmt_stream.len() {
        let opcode = fmt_stream[fmt_cursor];
        fmt_cursor += 1;
        match opcode {
            OP_HEADER => {
                let literal_len = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let literal_len = to_usize(literal_len, block_index)?;
                let end = fmt_cursor
                    .checked_add(literal_len)
                    .ok_or_else(|| block_error(block_index, "header length overflow"))?;
                let literal = fmt_stream
                    .get(fmt_cursor..end)
                    .ok_or_else(|| block_error(block_index, "header extends past stream"))?;
                out.extend_from_slice(literal);
                fmt_cursor = end;
            }
            OP_SEQ_RUN => {
                let content_len = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let term = *fmt_stream
                    .get(fmt_cursor)
                    .ok_or_else(|| block_error(block_index, "missing terminator kind"))?;
                fmt_cursor += 1;
                if term > TERM_CRLF {
                    return Err(block_error(block_index, "invalid terminator kind"));
                }
                let repeat = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let content_len = to_usize(content_len, block_index)?;
                let repeat = to_usize(repeat, block_index)?;
                for _ in 0..repeat {
                    for _ in 0..content_len {
                        let exception = exceptions.get(exc_index);
                        if let Some(entry) = exception
                            && entry.position == content_index
                        {
                            out.push(entry.byte);
                            exc_index += 1;
                        } else {
                            let byte = seq_stream
                                .get((canonical_index / 4) as usize)
                                .copied()
                                .ok_or_else(|| {
                                    block_error(block_index, "sequence stream truncated")
                                })?;
                            let shift = (canonical_index % 4) * 2;
                            let code = (byte >> shift) & 0x03;
                            out.push(canonical_byte(alphabet, code));
                            canonical_index += 1;
                        }
                        content_index += 1;
                    }
                    match term {
                        TERM_LF => out.push(b'\n'),
                        TERM_CRLF => out.extend_from_slice(b"\r\n"),
                        _ => {}
                    }
                }
            }
            _ => return Err(block_error(block_index, "invalid formatting opcode")),
        }
    }
    if content_index != total_content
        || canonical_index != canonical_count
        || exc_index != exceptions.len()
    {
        return Err(block_error(block_index, "stream consumption mismatch"));
    }
    if out.len() as u64 != raw_len {
        return Err(block_error(block_index, "decoded length mismatch"));
    }
    Ok(out)
}

struct SeqRun {
    content_len: usize,
    term: u8,
    repeat: u64,
}

struct FormatLayout {
    total_content: u64,
}

fn validate_formatting(
    fmt_stream: &[u8],
    raw_len: u64,
    block_index: u64,
) -> Result<FormatLayout, Error> {
    let mut cursor = 0usize;
    let mut raw_total = 0u64;
    let mut total_content = 0u64;
    while cursor < fmt_stream.len() {
        let opcode = fmt_stream[cursor];
        cursor += 1;
        match opcode {
            OP_HEADER => {
                let literal_len = read_varint(fmt_stream, &mut cursor, block_index)?;
                if literal_len == 0 {
                    return Err(block_error(block_index, "empty header literal"));
                }
                let literal_len_usize = to_usize(literal_len, block_index)?;
                let end = cursor
                    .checked_add(literal_len_usize)
                    .ok_or_else(|| block_error(block_index, "header length overflow"))?;
                let literal = fmt_stream
                    .get(cursor..end)
                    .ok_or_else(|| block_error(block_index, "header extends past stream"))?;
                if literal.first() != Some(&b'>') {
                    return Err(block_error(block_index, "header literal must start with >"));
                }
                raw_total = raw_total
                    .checked_add(literal_len)
                    .ok_or_else(|| block_error(block_index, "raw length overflow"))?;
                cursor = end;
            }
            OP_SEQ_RUN => {
                let content_len = read_varint(fmt_stream, &mut cursor, block_index)?;
                let term = *fmt_stream
                    .get(cursor)
                    .ok_or_else(|| block_error(block_index, "missing terminator kind"))?;
                cursor += 1;
                if term > TERM_CRLF {
                    return Err(block_error(block_index, "invalid terminator kind"));
                }
                let repeat = read_varint(fmt_stream, &mut cursor, block_index)?;
                if repeat == 0 {
                    return Err(block_error(block_index, "zero sequence run repeat"));
                }
                if term == TERM_NONE && (repeat != 1 || cursor != fmt_stream.len()) {
                    return Err(block_error(
                        block_index,
                        "unterminated line is not final or repeated",
                    ));
                }
                let line_content = content_len
                    .checked_mul(repeat)
                    .ok_or_else(|| block_error(block_index, "content length overflow"))?;
                total_content = total_content
                    .checked_add(line_content)
                    .ok_or_else(|| block_error(block_index, "content total overflow"))?;
                let term_len = match term {
                    TERM_LF => 1u64,
                    TERM_CRLF => 2u64,
                    _ => 0u64,
                };
                let line_bytes = content_len
                    .checked_add(term_len)
                    .ok_or_else(|| block_error(block_index, "line length overflow"))?;
                let bytes = line_bytes
                    .checked_mul(repeat)
                    .ok_or_else(|| block_error(block_index, "run length overflow"))?;
                raw_total = raw_total
                    .checked_add(bytes)
                    .ok_or_else(|| block_error(block_index, "raw length overflow"))?;
            }
            _ => return Err(block_error(block_index, "invalid formatting opcode")),
        }
    }
    if raw_total != raw_len {
        return Err(block_error(block_index, "formatting length mismatch"));
    }
    Ok(FormatLayout { total_content })
}

struct ExceptionEntry {
    position: u64,
    byte: u8,
}

fn parse_exceptions(
    exc_stream: &[u8],
    total_content: u64,
    alphabet: u8,
    block_index: u64,
) -> Result<Vec<ExceptionEntry>, Error> {
    let mut entries: Vec<ExceptionEntry> = Vec::new();
    let mut cursor = 0usize;
    while cursor < exc_stream.len() {
        let delta = read_varint(exc_stream, &mut cursor, block_index)?;
        let byte = *exc_stream
            .get(cursor)
            .ok_or_else(|| block_error(block_index, "truncated exception entry"))?;
        cursor += 1;
        if canonical_code(alphabet, byte).is_some() {
            return Err(block_error(block_index, "exception byte is canonical"));
        }
        let position = match entries.last() {
            Some(previous) => previous
                .position
                .checked_add(1)
                .and_then(|value| value.checked_add(delta))
                .ok_or_else(|| block_error(block_index, "exception position overflow"))?,
            None => delta,
        };
        if position >= total_content {
            return Err(block_error(block_index, "exception position out of range"));
        }
        entries.push(ExceptionEntry { position, byte });
    }
    Ok(entries)
}

fn read_varint(bytes: &[u8], cursor: &mut usize, block_index: u64) -> Result<u64, Error> {
    let (value, used) =
        decode_varint(&bytes[*cursor..]).map_err(|reason| block_error(block_index, reason))?;
    *cursor = cursor
        .checked_add(used)
        .ok_or_else(|| block_error(block_index, "varint cursor overflow"))?;
    Ok(value)
}

fn to_usize(value: u64, block_index: u64) -> Result<usize, Error> {
    usize::try_from(value).map_err(|_| block_error(block_index, "value exceeds address space"))
}

fn block_error(block: u64, reason: &'static str) -> Error {
    Error::CorruptBlock { block, reason }
}

fn count_rna_markers(raw: &[u8]) -> (u64, u64) {
    let mut u_count = 0u64;
    let mut t_count = 0u64;
    let mut position = 0usize;
    while position < raw.len() {
        let line_end = find_line_end(raw, position);
        let line = &raw[position..line_end];
        if line.first() != Some(&b'>') {
            let (content_len, _) = split_terminator(line);
            for &byte in &line[..content_len] {
                if byte == b'U' {
                    u_count += 1;
                } else if byte == b'T' {
                    t_count += 1;
                }
            }
        }
        position = line_end;
    }
    (t_count, u_count)
}

fn find_line_end(raw: &[u8], start: usize) -> usize {
    let rest = &raw[start..];
    match rest.iter().position(|&byte| byte == b'\n') {
        Some(offset) => start + offset + 1,
        None => raw.len(),
    }
}

fn split_terminator(line: &[u8]) -> (usize, u8) {
    if line.ends_with(b"\r\n") {
        (line.len() - 2, TERM_CRLF)
    } else if line.ends_with(b"\n") {
        (line.len() - 1, TERM_LF)
    } else {
        (line.len(), TERM_NONE)
    }
}

fn flush_run(fmt_stream: &mut Vec<u8>, run: &mut Option<SeqRun>) {
    if let Some(active) = run.take() {
        fmt_stream.push(OP_SEQ_RUN);
        encode_varint(active.content_len as u64, fmt_stream);
        fmt_stream.push(active.term);
        encode_varint(active.repeat, fmt_stream);
    }
}

fn canonical_code(alphabet: u8, byte: u8) -> Option<u8> {
    match byte {
        b'A' => Some(0),
        b'C' => Some(1),
        b'G' => Some(2),
        b'T' if alphabet == 0 => Some(3),
        b'U' if alphabet == 1 => Some(3),
        _ => None,
    }
}

fn canonical_byte(alphabet: u8, code: u8) -> u8 {
    match code {
        0 => b'A',
        1 => b'C',
        2 => b'G',
        3 if alphabet == 0 => b'T',
        _ => b'U',
    }
}

struct BasePacker {
    acc: u8,
    bits: u8,
}

impl BasePacker {
    fn new() -> Self {
        BasePacker { acc: 0, bits: 0 }
    }

    fn push(&mut self, code: u8, out: &mut Vec<u8>) {
        self.acc |= code << self.bits;
        self.bits += 2;
        if self.bits == 8 {
            out.push(self.acc);
            self.acc = 0;
            self.bits = 0;
        }
    }

    fn finish(self, out: &mut Vec<u8>) {
        if self.bits != 0 {
            out.push(self.acc);
        }
    }
}
