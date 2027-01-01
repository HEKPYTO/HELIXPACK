use crate::error::{
    Error, allocation_error, try_extend_from_slice, try_push, try_push_byte, try_reserve_exact,
};
use crate::format::try_encode_varint;

use super::{
    BasePacker, Emitter, OP_HEADER, OP_QUAL_RUN, OP_SEPARATOR, OP_SEQ_RUN, SequenceReader,
    TERM_CRLF, TERM_LF, TERM_NONE, block_error, canonical_code, find_line_end, parse_exceptions,
    read_varint, split_terminator, to_usize, validate_sequence_streams,
};

const QUALITY_RAW: u8 = 0;
const QUALITY_RLE: u8 = 1;

const LINE_HEADER: u8 = 0;
const LINE_SEQUENCE: u8 = 1;
const LINE_SEPARATOR: u8 = 2;
const LINE_QUALITY: u8 = 3;

const STAGE_HEADER: u8 = 0;
const STAGE_SEQUENCE: u8 = 1;
const STAGE_QUALITY: u8 = 2;

struct LineRef {
    start: usize,
    end: usize,
    kind: u8,
}

struct Run {
    opcode: u8,
    content_len: usize,
    term: u8,
    repeat: u64,
}

pub(super) fn encode(raw: &[u8]) -> Result<Option<Vec<u8>>, Error> {
    let Some(lines) = parse_structure(raw)? else {
        return Ok(None);
    };
    let mut t_count = 0u64;
    let mut u_count = 0u64;
    for line in &lines {
        if line.kind == LINE_SEQUENCE {
            let slice = &raw[line.start..line.end];
            let (content_len, _) = split_terminator(slice);
            for &byte in &slice[..content_len] {
                if byte == b'U' {
                    u_count += 1;
                } else if byte == b'T' {
                    t_count += 1;
                }
            }
        }
    }
    let alphabet = if u_count > t_count { 1u8 } else { 0u8 };

    let mut seq_stream = Vec::new();
    try_reserve_exact(&mut seq_stream, raw.len().div_ceil(4))?;
    let mut exceptions = Vec::new();
    let mut quality_raw = Vec::new();
    let mut fmt_stream = Vec::new();
    let mut packer = BasePacker::new();
    let mut pending_delta = 0u64;
    let mut run: Option<Run> = None;

    for line in &lines {
        let slice = &raw[line.start..line.end];
        match line.kind {
            LINE_HEADER => {
                flush_run(&mut fmt_stream, &mut run)?;
                try_push_byte(&mut fmt_stream, OP_HEADER)?;
                try_encode_varint(slice.len() as u64, &mut fmt_stream)?;
                try_extend_from_slice(&mut fmt_stream, slice)?;
            }
            LINE_SEPARATOR => {
                flush_run(&mut fmt_stream, &mut run)?;
                try_push_byte(&mut fmt_stream, OP_SEPARATOR)?;
                try_encode_varint(slice.len() as u64, &mut fmt_stream)?;
                try_extend_from_slice(&mut fmt_stream, slice)?;
            }
            LINE_SEQUENCE => {
                let (content_len, term) = split_terminator(slice);
                push_run(&mut fmt_stream, &mut run, OP_SEQ_RUN, content_len, term)?;
                for &byte in &slice[..content_len] {
                    if let Some(code) = canonical_code(alphabet, byte) {
                        packer.push(code, &mut seq_stream);
                        pending_delta += 1;
                    } else {
                        try_encode_varint(pending_delta, &mut exceptions)?;
                        try_push_byte(&mut exceptions, byte)?;
                        pending_delta = 0;
                    }
                }
            }
            LINE_QUALITY => {
                let (content_len, term) = split_terminator(slice);
                push_run(&mut fmt_stream, &mut run, OP_QUAL_RUN, content_len, term)?;
                try_extend_from_slice(&mut quality_raw, &slice[..content_len])?;
            }
            _ => return Ok(None),
        }
    }
    flush_run(&mut fmt_stream, &mut run)?;
    packer.finish(&mut seq_stream);
    if packer.failed() {
        return Err(allocation_error());
    }

    let rle = encode_rle(&quality_raw)?;
    let (quality_mode, quality_stream) = if rle.len() < quality_raw.len() {
        (QUALITY_RLE, rle)
    } else {
        (QUALITY_RAW, quality_raw)
    };

    let total = seq_stream
        .len()
        .checked_add(exceptions.len())
        .and_then(|value| value.checked_add(quality_stream.len()))
        .and_then(|value| value.checked_add(fmt_stream.len()))
        .and_then(|value| value.checked_add(32))
        .ok_or_else(allocation_error)?;
    let mut payload = Vec::new();
    try_reserve_exact(&mut payload, total)?;
    try_push_byte(&mut payload, alphabet)?;
    try_push_byte(&mut payload, quality_mode)?;
    try_encode_varint(seq_stream.len() as u64, &mut payload)?;
    try_encode_varint(exceptions.len() as u64, &mut payload)?;
    try_encode_varint(quality_stream.len() as u64, &mut payload)?;
    try_encode_varint(fmt_stream.len() as u64, &mut payload)?;
    try_extend_from_slice(&mut payload, &seq_stream)?;
    try_extend_from_slice(&mut payload, &exceptions)?;
    try_extend_from_slice(&mut payload, &quality_stream)?;
    try_extend_from_slice(&mut payload, &fmt_stream)?;
    Ok(Some(payload))
}

pub(super) fn decode_stream(
    stored: &[u8],
    raw_len: u64,
    block_index: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
    if stored.len() < 2 {
        return Err(block_error(block_index, "truncated codec payload"));
    }
    let alphabet = stored[0];
    if alphabet > 1 {
        return Err(block_error(block_index, "invalid alphabet"));
    }
    let quality_mode = stored[1];
    if quality_mode > QUALITY_RLE {
        return Err(block_error(block_index, "invalid quality mode"));
    }
    let mut cursor = 2usize;
    let seq_len = read_varint(stored, &mut cursor, block_index)?;
    let exc_len = read_varint(stored, &mut cursor, block_index)?;
    let qual_len = read_varint(stored, &mut cursor, block_index)?;
    let fmt_len = read_varint(stored, &mut cursor, block_index)?;
    let seq_len = to_usize(seq_len, block_index)?;
    let exc_len = to_usize(exc_len, block_index)?;
    let qual_len = to_usize(qual_len, block_index)?;
    let fmt_len = to_usize(fmt_len, block_index)?;
    let seq_end = cursor
        .checked_add(seq_len)
        .ok_or_else(|| block_error(block_index, "sequence stream length overflow"))?;
    let exc_end = seq_end
        .checked_add(exc_len)
        .ok_or_else(|| block_error(block_index, "exception stream length overflow"))?;
    let qual_end = exc_end
        .checked_add(qual_len)
        .ok_or_else(|| block_error(block_index, "quality stream length overflow"))?;
    let fmt_end = qual_end
        .checked_add(fmt_len)
        .ok_or_else(|| block_error(block_index, "formatting stream length overflow"))?;
    if fmt_end != stored.len() {
        return Err(block_error(block_index, "payload length mismatch"));
    }
    let seq_stream = &stored[cursor..seq_end];
    let exc_stream = &stored[seq_end..exc_end];
    let qual_stream = &stored[exc_end..qual_end];
    let fmt_stream = &stored[qual_end..fmt_end];

    let layout = validate_formatting(fmt_stream, raw_len, block_index)?;
    let exceptions = parse_exceptions(exc_stream, layout.seq_content, alphabet, block_index)?;
    let canonical_count = validate_sequence_streams(
        seq_stream,
        layout.seq_content,
        exceptions.len() as u64,
        block_index,
    )?;
    validate_quality(quality_mode, qual_stream, layout.qual_content, block_index)?;

    let mut quality = QualityReader::new(quality_mode, qual_stream, block_index);
    let mut emitter = Emitter::new(sink, raw_len, block_index)?;
    let mut fmt_cursor = 0usize;
    let mut content_index = 0u64;
    let mut qual_index = 0u64;
    let mut sequence = SequenceReader::new(seq_stream, &exceptions, alphabet, block_index);
    while fmt_cursor < fmt_stream.len() {
        let opcode = fmt_stream[fmt_cursor];
        fmt_cursor += 1;
        match opcode {
            OP_HEADER | OP_SEPARATOR => {
                let literal_len = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let literal_len = to_usize(literal_len, block_index)?;
                let end = fmt_cursor
                    .checked_add(literal_len)
                    .ok_or_else(|| block_error(block_index, "literal length overflow"))?;
                let literal = fmt_stream
                    .get(fmt_cursor..end)
                    .ok_or_else(|| block_error(block_index, "literal extends past stream"))?;
                emitter.push_slice(literal)?;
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
                    if content_len > 0 {
                        let first = sequence.next_byte(content_index)?;
                        content_index = content_index
                            .checked_add(1)
                            .ok_or_else(|| block_error(block_index, "content index overflow"))?;
                        if matches!(first, b'+' | b'-') {
                            return Err(block_error(
                                block_index,
                                "sequence line starts with separator marker",
                            ));
                        }
                        emitter.push_byte(first)?;
                        for _ in 1..content_len {
                            let byte = sequence.next_byte(content_index)?;
                            content_index = content_index.checked_add(1).ok_or_else(|| {
                                block_error(block_index, "content index overflow")
                            })?;
                            emitter.push_byte(byte)?;
                        }
                    }
                    emitter.push_terminator(term)?;
                }
            }
            OP_QUAL_RUN => {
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
                        let byte = quality.next_byte()?;
                        emitter.push_byte(byte)?;
                    }
                    qual_index = qual_index
                        .checked_add(content_len as u64)
                        .ok_or_else(|| block_error(block_index, "quality offset overflow"))?;
                    emitter.push_terminator(term)?;
                }
            }
            _ => return Err(block_error(block_index, "invalid formatting opcode")),
        }
    }
    if content_index != layout.seq_content
        || sequence.canonical_consumed() != canonical_count
        || sequence.exceptions_consumed() != exceptions.len()
        || qual_index != layout.qual_content
    {
        return Err(block_error(block_index, "stream consumption mismatch"));
    }
    emitter.finish()
}

struct FormatLayout {
    seq_content: u64,
    qual_content: u64,
}

fn validate_formatting(
    fmt_stream: &[u8],
    raw_len: u64,
    block_index: u64,
) -> Result<FormatLayout, Error> {
    let mut cursor = 0usize;
    let mut raw_total = 0u64;
    let mut seq_content = 0u64;
    let mut qual_content = 0u64;
    let mut stage = STAGE_HEADER;
    let mut seen_record = false;
    let mut record_seq = 0u64;
    let mut record_qual = 0u64;
    while cursor < fmt_stream.len() {
        let opcode = fmt_stream[cursor];
        cursor += 1;
        match opcode {
            OP_HEADER | OP_SEPARATOR => {
                let literal_len = read_varint(fmt_stream, &mut cursor, block_index)?;
                if literal_len == 0 {
                    return Err(block_error(block_index, "empty literal line"));
                }
                let literal_len_usize = to_usize(literal_len, block_index)?;
                let end = cursor
                    .checked_add(literal_len_usize)
                    .ok_or_else(|| block_error(block_index, "literal length overflow"))?;
                let literal = fmt_stream
                    .get(cursor..end)
                    .ok_or_else(|| block_error(block_index, "literal extends past stream"))?;
                let prefix_ok = if opcode == OP_HEADER {
                    literal.first() == Some(&b'@')
                } else {
                    matches!(literal.first(), Some(b'+' | b'-'))
                };
                let line_end = literal.iter().position(|&byte| byte == b'\n');
                if !prefix_ok || line_end != Some(literal.len() - 1) {
                    return Err(block_error(block_index, "literal is not one line"));
                }
                if opcode == OP_HEADER {
                    if stage != STAGE_HEADER {
                        return Err(block_error(block_index, "unexpected header line"));
                    }
                    stage = STAGE_SEQUENCE;
                    seen_record = true;
                    record_seq = 0;
                    record_qual = 0;
                } else {
                    if stage != STAGE_SEQUENCE {
                        return Err(block_error(block_index, "unexpected separator line"));
                    }
                    stage = STAGE_QUALITY;
                    record_qual = 0;
                }
                raw_total = raw_total
                    .checked_add(literal_len)
                    .ok_or_else(|| block_error(block_index, "raw length overflow"))?;
                cursor = end;
            }
            OP_SEQ_RUN | OP_QUAL_RUN => {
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
                    return Err(block_error(block_index, "zero run repeat"));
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
                if opcode == OP_SEQ_RUN {
                    if stage != STAGE_SEQUENCE {
                        return Err(block_error(
                            block_index,
                            "sequence line outside record body",
                        ));
                    }
                    record_seq = record_seq
                        .checked_add(line_content)
                        .ok_or_else(|| block_error(block_index, "sequence total overflow"))?;
                    seq_content = seq_content
                        .checked_add(line_content)
                        .ok_or_else(|| block_error(block_index, "content total overflow"))?;
                } else {
                    if stage != STAGE_QUALITY {
                        return Err(block_error(block_index, "quality line outside record tail"));
                    }
                    if line_content > record_seq - record_qual {
                        return Err(block_error(block_index, "quality content exceeds sequence"));
                    }
                    if content_len == 0 && record_qual == record_seq && repeat != 1 {
                        return Err(block_error(block_index, "repeated empty quality line"));
                    }
                    record_qual = record_qual
                        .checked_add(line_content)
                        .ok_or_else(|| block_error(block_index, "quality total overflow"))?;
                    qual_content = qual_content
                        .checked_add(line_content)
                        .ok_or_else(|| block_error(block_index, "content total overflow"))?;
                    if record_qual == record_seq {
                        stage = STAGE_HEADER;
                    }
                }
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
    if !seen_record || stage != STAGE_HEADER {
        return Err(block_error(
            block_index,
            "incomplete FASTQ record structure",
        ));
    }
    if raw_total != raw_len {
        return Err(block_error(block_index, "formatting length mismatch"));
    }
    Ok(FormatLayout {
        seq_content,
        qual_content,
    })
}

fn validate_quality(mode: u8, stream: &[u8], total: u64, block_index: u64) -> Result<(), Error> {
    match mode {
        QUALITY_RAW => {
            if stream.len() as u64 != total {
                return Err(block_error(block_index, "quality stream length mismatch"));
            }
            if stream.contains(&b'\n') {
                return Err(block_error(block_index, "line break in quality content"));
            }
            Ok(())
        }
        QUALITY_RLE => {
            let mut cursor = 0usize;
            let mut produced = 0u64;
            let mut previous: Option<u8> = None;
            while cursor < stream.len() {
                let run = read_varint(stream, &mut cursor, block_index)?;
                if run == 0 {
                    return Err(block_error(block_index, "zero quality run"));
                }
                let byte = *stream
                    .get(cursor)
                    .ok_or_else(|| block_error(block_index, "truncated quality run"))?;
                cursor += 1;
                if byte == b'\n' {
                    return Err(block_error(block_index, "line break in quality content"));
                }
                if previous == Some(byte) {
                    return Err(block_error(block_index, "adjacent equal quality runs"));
                }
                previous = Some(byte);
                produced = produced
                    .checked_add(run)
                    .ok_or_else(|| block_error(block_index, "quality length overflow"))?;
                if produced > total {
                    return Err(block_error(block_index, "quality run exceeds content"));
                }
            }
            if produced != total {
                return Err(block_error(block_index, "quality stream length mismatch"));
            }
            Ok(())
        }
        _ => Err(block_error(block_index, "invalid quality mode")),
    }
}

struct QualityReader<'a> {
    mode: u8,
    stream: &'a [u8],
    cursor: usize,
    run_remaining: u64,
    current: u8,
    block_index: u64,
}

impl<'a> QualityReader<'a> {
    fn new(mode: u8, stream: &'a [u8], block_index: u64) -> Self {
        QualityReader {
            mode,
            stream,
            cursor: 0,
            run_remaining: 0,
            current: 0,
            block_index,
        }
    }

    fn next_byte(&mut self) -> Result<u8, Error> {
        match self.mode {
            QUALITY_RAW => {
                let byte = *self
                    .stream
                    .get(self.cursor)
                    .ok_or_else(|| block_error(self.block_index, "quality stream truncated"))?;
                self.cursor += 1;
                Ok(byte)
            }
            QUALITY_RLE => {
                if self.run_remaining == 0 {
                    let mut cursor = self.cursor;
                    let run = read_varint(self.stream, &mut cursor, self.block_index)?;
                    let byte = *self
                        .stream
                        .get(cursor)
                        .ok_or_else(|| block_error(self.block_index, "truncated quality run"))?;
                    cursor += 1;
                    self.cursor = cursor;
                    self.run_remaining = run;
                    self.current = byte;
                }
                if self.run_remaining == 0 {
                    return Err(block_error(self.block_index, "zero quality run"));
                }
                self.run_remaining -= 1;
                Ok(self.current)
            }
            _ => Err(block_error(self.block_index, "invalid quality mode")),
        }
    }
}

fn parse_structure(raw: &[u8]) -> Result<Option<Vec<LineRef>>, Error> {
    let mut lines = Vec::new();
    let mut position = 0usize;
    while position < raw.len() {
        let header_end = find_line_end(raw, position);
        if raw[position] != b'@' {
            return Ok(None);
        }
        try_push(
            &mut lines,
            LineRef {
                start: position,
                end: header_end,
                kind: LINE_HEADER,
            },
        )?;
        position = header_end;
        let mut seq_total = 0u64;
        loop {
            if position >= raw.len() {
                return Ok(None);
            }
            let end = find_line_end(raw, position);
            let line = &raw[position..end];
            if matches!(line.first(), Some(b'+' | b'-')) {
                try_push(
                    &mut lines,
                    LineRef {
                        start: position,
                        end,
                        kind: LINE_SEPARATOR,
                    },
                )?;
                position = end;
                break;
            }
            let (content_len, _) = split_terminator(line);
            let Some(next) = seq_total.checked_add(content_len as u64) else {
                return Ok(None);
            };
            seq_total = next;
            try_push(
                &mut lines,
                LineRef {
                    start: position,
                    end,
                    kind: LINE_SEQUENCE,
                },
            )?;
            position = end;
        }
        let mut qual_total = 0u64;
        loop {
            if position >= raw.len() {
                return Ok(None);
            }
            let end = find_line_end(raw, position);
            let line = &raw[position..end];
            let (content_len, _) = split_terminator(line);
            let Some(next) = qual_total.checked_add(content_len as u64) else {
                return Ok(None);
            };
            qual_total = next;
            if qual_total > seq_total {
                return Ok(None);
            }
            try_push(
                &mut lines,
                LineRef {
                    start: position,
                    end,
                    kind: LINE_QUALITY,
                },
            )?;
            position = end;
            if qual_total == seq_total {
                break;
            }
        }
    }
    Ok(Some(lines))
}

fn encode_rle(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        let start = index;
        while index < bytes.len() && bytes[index] == byte {
            index += 1;
        }
        try_encode_varint((index - start) as u64, &mut out)?;
        try_push_byte(&mut out, byte)?;
    }
    Ok(out)
}

fn push_run(
    fmt_stream: &mut Vec<u8>,
    run: &mut Option<Run>,
    opcode: u8,
    content_len: usize,
    term: u8,
) -> Result<(), Error> {
    if let Some(active) = run.as_mut()
        && active.opcode == opcode
        && active.content_len == content_len
        && active.term == term
    {
        active.repeat += 1;
        return Ok(());
    }
    flush_run(fmt_stream, run)?;
    *run = Some(Run {
        opcode,
        content_len,
        term,
        repeat: 1,
    });
    Ok(())
}

fn flush_run(fmt_stream: &mut Vec<u8>, run: &mut Option<Run>) -> Result<(), Error> {
    if let Some(active) = run.take() {
        try_push_byte(fmt_stream, active.opcode)?;
        try_encode_varint(active.content_len as u64, fmt_stream)?;
        try_push_byte(fmt_stream, active.term)?;
        try_encode_varint(active.repeat, fmt_stream)?;
    }
    Ok(())
}
