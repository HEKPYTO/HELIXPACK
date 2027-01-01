mod fasta;
mod fastq;

use std::borrow::Cow;

use crate::error::{Error, try_extend_from_slice, try_push, try_push_byte, try_reserve_exact};
use crate::format::{ContentKind, decode_varint};

pub const CODEC_RAW: u32 = 0;
pub const CODEC_FASTA_STREAM_V1: u32 = 1;
pub const CODEC_FASTQ_STREAM_V1: u32 = 2;

pub(super) const OP_HEADER: u8 = 0x01;
pub(super) const OP_SEQ_RUN: u8 = 0x02;
pub(super) const OP_SEPARATOR: u8 = 0x03;
pub(super) const OP_QUAL_RUN: u8 = 0x04;

pub(super) const TERM_NONE: u8 = 0;
pub(super) const TERM_LF: u8 = 1;
pub(super) const TERM_CRLF: u8 = 2;

pub(super) const STREAM_CHUNK_SIZE: usize = 64 * 1024;

pub(super) fn stream_chunk_take(buffer_len: usize, remaining: usize) -> usize {
    (STREAM_CHUNK_SIZE - buffer_len).min(remaining)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockCodec {
    Raw,
    FastaStream,
    FastqStream,
}

pub(super) fn classify_block_codec(codec_id: u32) -> Result<BlockCodec, Error> {
    match codec_id {
        CODEC_RAW => Ok(BlockCodec::Raw),
        CODEC_FASTA_STREAM_V1 => Ok(BlockCodec::FastaStream),
        CODEC_FASTQ_STREAM_V1 => Ok(BlockCodec::FastqStream),
        other => Err(Error::UnsupportedCodec(other)),
    }
}

pub fn validate_codec_id(codec_id: u32, kind: ContentKind) -> Result<(), Error> {
    match (kind, codec_id) {
        (_, CODEC_RAW) => Ok(()),
        (ContentKind::Fasta, CODEC_FASTA_STREAM_V1) => Ok(()),
        (ContentKind::Fastq, CODEC_FASTQ_STREAM_V1) => Ok(()),
        (_, CODEC_FASTA_STREAM_V1) | (_, CODEC_FASTQ_STREAM_V1) => Err(Error::InvalidLayout(
            "block codec is not allowed for this content kind",
        )),
        (_, other) => Err(Error::UnsupportedCodec(other)),
    }
}

pub fn encode_block<'a>(kind: ContentKind, raw: &'a [u8]) -> (u32, Cow<'a, [u8]>) {
    match try_encode_block(kind, raw) {
        Ok(encoded) => encoded,
        Err(_) => (CODEC_RAW, Cow::Borrowed(raw)),
    }
}

pub(crate) fn try_encode_block<'a>(
    kind: ContentKind,
    raw: &'a [u8],
) -> Result<(u32, Cow<'a, [u8]>), Error> {
    let encoded = match kind {
        ContentKind::Generic => None,
        ContentKind::Fasta => Some((CODEC_FASTA_STREAM_V1, fasta::encode(raw)?)),
        ContentKind::Fastq => fastq::encode(raw)?.map(|payload| (CODEC_FASTQ_STREAM_V1, payload)),
    };
    if let Some((codec_id, payload)) = encoded
        && payload.len() < raw.len()
    {
        return Ok((codec_id, Cow::Owned(payload)));
    }
    Ok((CODEC_RAW, Cow::Borrowed(raw)))
}

pub fn decode_block<'a>(
    codec_id: u32,
    stored: &'a [u8],
    raw_len: u64,
    block_index: u64,
) -> Result<Cow<'a, [u8]>, Error> {
    if codec_id == CODEC_RAW {
        if stored.len() as u64 != raw_len {
            return Err(block_error(block_index, "raw block length mismatch"));
        }
        return Ok(Cow::Borrowed(stored));
    }
    match codec_id {
        CODEC_FASTA_STREAM_V1 | CODEC_FASTQ_STREAM_V1 => {
            let mut out = Vec::new();
            decode_block_to(codec_id, stored, raw_len, block_index, &mut |chunk| {
                try_extend_from_slice(&mut out, chunk)?;
                Ok(())
            })?;
            Ok(Cow::Owned(out))
        }
        other => Err(Error::UnsupportedCodec(other)),
    }
}

pub(crate) fn decode_raw_block_to(
    stored: &[u8],
    raw_len: u64,
    block_index: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    if stored.len() as u64 != raw_len {
        return Err(block_error(block_index, "raw block length mismatch"));
    }
    for chunk in stored.chunks(STREAM_CHUNK_SIZE) {
        sink(chunk)?;
    }
    Ok(())
}

pub(crate) fn decode_block_to(
    codec_id: u32,
    stored: &[u8],
    raw_len: u64,
    block_index: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    match classify_block_codec(codec_id)? {
        BlockCodec::Raw => decode_raw_block_to(stored, raw_len, block_index, sink),
        BlockCodec::FastaStream => fasta::decode_stream(stored, raw_len, block_index, sink),
        BlockCodec::FastqStream => fastq::decode_stream(stored, raw_len, block_index, sink),
    }
}

pub(super) fn block_error(block: u64, reason: &'static str) -> Error {
    Error::CorruptBlock { block, reason }
}

pub(super) fn read_varint(
    bytes: &[u8],
    cursor: &mut usize,
    block_index: u64,
) -> Result<u64, Error> {
    let (value, used) =
        decode_varint(&bytes[*cursor..]).map_err(|reason| block_error(block_index, reason))?;
    *cursor = cursor
        .checked_add(used)
        .ok_or_else(|| block_error(block_index, "varint cursor overflow"))?;
    Ok(value)
}

pub(super) fn to_usize(value: u64, block_index: u64) -> Result<usize, Error> {
    usize::try_from(value).map_err(|_| block_error(block_index, "value exceeds address space"))
}

pub(super) fn find_line_end(raw: &[u8], start: usize) -> usize {
    let rest = &raw[start..];
    match rest.iter().position(|&byte| byte == b'\n') {
        Some(offset) => start + offset + 1,
        None => raw.len(),
    }
}

pub(super) fn split_terminator(line: &[u8]) -> (usize, u8) {
    if line.ends_with(b"\r\n") {
        (line.len() - 2, TERM_CRLF)
    } else if line.ends_with(b"\n") {
        (line.len() - 1, TERM_LF)
    } else {
        (line.len(), TERM_NONE)
    }
}

pub(super) fn canonical_code(alphabet: u8, byte: u8) -> Option<u8> {
    match byte {
        b'A' => Some(0),
        b'C' => Some(1),
        b'G' => Some(2),
        b'T' if alphabet == 0 => Some(3),
        b'U' if alphabet == 1 => Some(3),
        _ => None,
    }
}

pub(super) fn canonical_byte(alphabet: u8, code: u8) -> u8 {
    match code {
        0 => b'A',
        1 => b'C',
        2 => b'G',
        3 if alphabet == 0 => b'T',
        _ => b'U',
    }
}

pub(super) struct BasePacker {
    acc: u8,
    bits: u8,
    failed: bool,
}

impl BasePacker {
    pub(super) fn new() -> Self {
        BasePacker {
            acc: 0,
            bits: 0,
            failed: false,
        }
    }

    pub(super) fn push(&mut self, code: u8, out: &mut Vec<u8>) {
        if self.failed {
            return;
        }
        self.acc |= code << self.bits;
        self.bits += 2;
        if self.bits == 8 {
            if out.len() == out.capacity() {
                self.failed = true;
                return;
            }
            out.push(self.acc);
            self.acc = 0;
            self.bits = 0;
        }
    }

    pub(super) fn finish(&mut self, out: &mut Vec<u8>) {
        if self.bits != 0 {
            if out.len() == out.capacity() {
                self.failed = true;
                return;
            }
            out.push(self.acc);
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.failed
    }
}

pub(super) struct ExceptionEntry {
    pub(super) position: u64,
    pub(super) byte: u8,
}

pub(super) fn parse_exceptions(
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
        if byte == b'\n' {
            return Err(block_error(block_index, "line break in sequence content"));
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
        try_push(&mut entries, ExceptionEntry { position, byte })?;
    }
    Ok(entries)
}

pub(super) fn validate_sequence_streams(
    seq_stream: &[u8],
    total_content: u64,
    exception_count: u64,
    block_index: u64,
) -> Result<u64, Error> {
    if exception_count > total_content {
        return Err(block_error(
            block_index,
            "exception count exceeds content length",
        ));
    }
    let canonical_count = total_content - exception_count;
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
    Ok(canonical_count)
}

pub(super) struct StreamBudget {
    pub(super) total: u64,
    pub(super) limit: u64,
    pub(super) block_index: u64,
}

impl StreamBudget {
    pub(super) fn new(limit: u64, block_index: u64) -> Result<Self, Error> {
        if limit > isize::MAX as u64 {
            return Err(block_error(block_index, "decoded length overflow"));
        }
        Ok(StreamBudget {
            total: 0,
            limit,
            block_index,
        })
    }

    pub(super) fn account(&mut self, len: u64) -> Result<(), Error> {
        let next = self
            .total
            .checked_add(len)
            .ok_or_else(|| block_error(self.block_index, "decoded length overflow"))?;
        if next > self.limit {
            return Err(block_error(self.block_index, "decoded length mismatch"));
        }
        self.total = next;
        Ok(())
    }

    pub(super) fn is_complete(&self) -> bool {
        self.total == self.limit
    }
}

pub(super) struct Emitter<'a> {
    sink: &'a mut dyn FnMut(&[u8]) -> Result<(), Error>,
    buffer: Vec<u8>,
    budget: StreamBudget,
}

impl<'a> Emitter<'a> {
    pub(super) fn new(
        sink: &'a mut dyn FnMut(&[u8]) -> Result<(), Error>,
        limit: u64,
        block_index: u64,
    ) -> Result<Self, Error> {
        let budget = StreamBudget::new(limit, block_index)?;
        let mut buffer = Vec::new();
        try_reserve_exact(&mut buffer, STREAM_CHUNK_SIZE)?;
        Ok(Emitter {
            sink,
            buffer,
            budget,
        })
    }

    fn flush(&mut self) -> Result<(), Error> {
        if !self.buffer.is_empty() {
            (self.sink)(&self.buffer)?;
            self.buffer.clear();
        }
        Ok(())
    }

    pub(super) fn push_byte(&mut self, byte: u8) -> Result<(), Error> {
        self.budget.account(1)?;
        if self.buffer.len() == STREAM_CHUNK_SIZE {
            self.flush()?;
        }
        try_push_byte(&mut self.buffer, byte)?;
        Ok(())
    }

    pub(super) fn push_slice(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.is_empty() {
            return Ok(());
        }
        self.budget.account(bytes.len() as u64)?;
        let mut rest = bytes;
        while !rest.is_empty() {
            let take = stream_chunk_take(self.buffer.len(), rest.len());
            try_extend_from_slice(&mut self.buffer, &rest[..take])?;
            rest = &rest[take..];
            if self.buffer.len() == STREAM_CHUNK_SIZE {
                self.flush()?;
            }
        }
        Ok(())
    }

    pub(super) fn push_terminator(&mut self, term: u8) -> Result<(), Error> {
        match term {
            TERM_LF => self.push_byte(b'\n'),
            TERM_CRLF => {
                self.push_byte(b'\r')?;
                self.push_byte(b'\n')
            }
            _ => Ok(()),
        }
    }

    pub(super) fn finish(mut self) -> Result<(), Error> {
        if !self.budget.is_complete() {
            return Err(block_error(
                self.budget.block_index,
                "decoded length mismatch",
            ));
        }
        self.flush()
    }
}

pub(super) struct SequenceReader<'a> {
    seq_stream: &'a [u8],
    exceptions: &'a [ExceptionEntry],
    canonical_index: u64,
    exception_index: usize,
    alphabet: u8,
    block_index: u64,
}

impl<'a> SequenceReader<'a> {
    pub(super) fn new(
        seq_stream: &'a [u8],
        exceptions: &'a [ExceptionEntry],
        alphabet: u8,
        block_index: u64,
    ) -> Self {
        SequenceReader {
            seq_stream,
            exceptions,
            canonical_index: 0,
            exception_index: 0,
            alphabet,
            block_index,
        }
    }

    pub(super) fn next_byte(&mut self, content_index: u64) -> Result<u8, Error> {
        if let Some(entry) = self.exceptions.get(self.exception_index)
            && entry.position == content_index
        {
            self.exception_index += 1;
            return Ok(entry.byte);
        }
        let byte = self
            .seq_stream
            .get((self.canonical_index / 4) as usize)
            .copied()
            .ok_or_else(|| block_error(self.block_index, "sequence stream truncated"))?;
        let shift = (self.canonical_index % 4) * 2;
        let code = (byte >> shift) & 0x03;
        self.canonical_index += 1;
        Ok(canonical_byte(self.alphabet, code))
    }

    pub(super) fn canonical_consumed(&self) -> u64 {
        self.canonical_index
    }

    pub(super) fn exceptions_consumed(&self) -> usize {
        self.exception_index
    }
}
