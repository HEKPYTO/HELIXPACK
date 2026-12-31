use crate::error::Error;
use crate::format::encode_varint;

use super::{
    BasePacker, OP_HEADER, OP_QUAL_RUN, OP_SEPARATOR, OP_SEQ_RUN, SequenceReader, TERM_CRLF,
    TERM_LF, TERM_NONE, block_error, canonical_code, find_line_end, parse_exceptions, read_varint,
    split_terminator, to_usize, validate_sequence_streams,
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

pub(super) fn encode(raw: &[u8]) -> Option<Vec<u8>> {
    let lines = parse_structure(raw)?;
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
                flush_run(&mut fmt_stream, &mut run);
                fmt_stream.push(OP_HEADER);
                encode_varint(slice.len() as u64, &mut fmt_stream);
                fmt_stream.extend_from_slice(slice);
            }
            LINE_SEPARATOR => {
                flush_run(&mut fmt_stream, &mut run);
                fmt_stream.push(OP_SEPARATOR);
                encode_varint(slice.len() as u64, &mut fmt_stream);
                fmt_stream.extend_from_slice(slice);
            }
            LINE_SEQUENCE => {
                let (content_len, term) = split_terminator(slice);
                push_run(&mut fmt_stream, &mut run, OP_SEQ_RUN, content_len, term);
                for &byte in &slice[..content_len] {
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
            LINE_QUALITY => {
                let (content_len, term) = split_terminator(slice);
                push_run(&mut fmt_stream, &mut run, OP_QUAL_RUN, content_len, term);
                quality_raw.extend_from_slice(&slice[..content_len]);
            }
            _ => return None,
        }
    }
    flush_run(&mut fmt_stream, &mut run);
    packer.finish(&mut seq_stream);

    let rle = encode_rle(&quality_raw);
    let (quality_mode, quality_stream) = if rle.len() < quality_raw.len() {
        (QUALITY_RLE, rle)
    } else {
        (QUALITY_RAW, quality_raw)
    };

    let mut payload = Vec::with_capacity(
        seq_stream.len() + exceptions.len() + quality_stream.len() + fmt_stream.len() + 32,
    );
    payload.push(alphabet);
    payload.push(quality_mode);
    encode_varint(seq_stream.len() as u64, &mut payload);
    encode_varint(exceptions.len() as u64, &mut payload);
    encode_varint(quality_stream.len() as u64, &mut payload);
    encode_varint(fmt_stream.len() as u64, &mut payload);
    payload.extend_from_slice(&seq_stream);
    payload.extend_from_slice(&exceptions);
    payload.extend_from_slice(&quality_stream);
    payload.extend_from_slice(&fmt_stream);
    Some(payload)
}

pub(super) fn decode(stored: &[u8], raw_len: u64, block_index: u64) -> Result<Vec<u8>, Error> {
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
    let quality = decode_quality(quality_mode, qual_stream, layout.qual_content, block_index)?;

    let raw_capacity = to_usize(raw_len, block_index)?;
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(raw_capacity)
        .map_err(|_| block_error(block_index, "decoded length overflow"))?;
    let mut fmt_cursor = 0usize;
    let mut content_index = 0u64;
    let mut qual_index = 0usize;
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
                out.extend_from_slice(literal);
                fmt_cursor = end;
            }
            OP_SEQ_RUN => {
                let content_len = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let term = *fmt_stream
                    .get(fmt_cursor)
                    .ok_or_else(|| block_error(block_index, "missing terminator kind"))?;
                fmt_cursor += 1;
                let repeat = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let content_len = to_usize(content_len, block_index)?;
                let repeat = to_usize(repeat, block_index)?;
                for _ in 0..repeat {
                    for _ in 0..content_len {
                        out.push(sequence.next_byte(content_index)?);
                        content_index += 1;
                    }
                    push_terminator(&mut out, term);
                }
            }
            OP_QUAL_RUN => {
                let content_len = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let term = *fmt_stream
                    .get(fmt_cursor)
                    .ok_or_else(|| block_error(block_index, "missing terminator kind"))?;
                fmt_cursor += 1;
                let repeat = read_varint(fmt_stream, &mut fmt_cursor, block_index)?;
                let content_len = to_usize(content_len, block_index)?;
                let repeat = to_usize(repeat, block_index)?;
                for _ in 0..repeat {
                    let end = qual_index
                        .checked_add(content_len)
                        .ok_or_else(|| block_error(block_index, "quality offset overflow"))?;
                    let slice = quality
                        .get(qual_index..end)
                        .ok_or_else(|| block_error(block_index, "quality stream truncated"))?;
                    out.extend_from_slice(slice);
                    qual_index = end;
                    push_terminator(&mut out, term);
                }
            }
            _ => return Err(block_error(block_index, "invalid formatting opcode")),
        }
    }
    if content_index != layout.seq_content
        || sequence.canonical_consumed() != canonical_count
        || sequence.exceptions_consumed() != exceptions.len()
        || qual_index as u64 != layout.qual_content
    {
        return Err(block_error(block_index, "stream consumption mismatch"));
    }
    if out.len() as u64 != raw_len {
        return Err(block_error(block_index, "decoded length mismatch"));
    }
    Ok(out)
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

fn decode_quality(mode: u8, stream: &[u8], total: u64, block_index: u64) -> Result<Vec<u8>, Error> {
    let capacity = to_usize(total, block_index)?;
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(capacity)
        .map_err(|_| block_error(block_index, "quality length overflow"))?;
    match mode {
        QUALITY_RAW => {
            if stream.len() as u64 != total {
                return Err(block_error(block_index, "quality stream length mismatch"));
            }
            out.extend_from_slice(stream);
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
                for _ in 0..run {
                    out.push(byte);
                }
            }
            if produced != total {
                return Err(block_error(block_index, "quality stream length mismatch"));
            }
        }
        _ => return Err(block_error(block_index, "invalid quality mode")),
    }
    Ok(out)
}

fn parse_structure(raw: &[u8]) -> Option<Vec<LineRef>> {
    let mut lines = Vec::new();
    let mut position = 0usize;
    while position < raw.len() {
        let header_end = find_line_end(raw, position);
        if raw[position] != b'@' {
            return None;
        }
        lines.push(LineRef {
            start: position,
            end: header_end,
            kind: LINE_HEADER,
        });
        position = header_end;
        let mut seq_total = 0u64;
        loop {
            if position >= raw.len() {
                return None;
            }
            let end = find_line_end(raw, position);
            let line = &raw[position..end];
            if matches!(line.first(), Some(b'+' | b'-')) {
                lines.push(LineRef {
                    start: position,
                    end,
                    kind: LINE_SEPARATOR,
                });
                position = end;
                break;
            }
            let (content_len, _) = split_terminator(line);
            seq_total = seq_total.checked_add(content_len as u64)?;
            lines.push(LineRef {
                start: position,
                end,
                kind: LINE_SEQUENCE,
            });
            position = end;
        }
        let mut qual_total = 0u64;
        loop {
            if position >= raw.len() {
                return None;
            }
            let end = find_line_end(raw, position);
            let line = &raw[position..end];
            let (content_len, _) = split_terminator(line);
            qual_total = qual_total.checked_add(content_len as u64)?;
            if qual_total > seq_total {
                return None;
            }
            lines.push(LineRef {
                start: position,
                end,
                kind: LINE_QUALITY,
            });
            position = end;
            if qual_total == seq_total {
                break;
            }
        }
    }
    Some(lines)
}

fn encode_rle(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        let byte = bytes[index];
        let start = index;
        while index < bytes.len() && bytes[index] == byte {
            index += 1;
        }
        encode_varint((index - start) as u64, &mut out);
        out.push(byte);
    }
    out
}

fn push_run(
    fmt_stream: &mut Vec<u8>,
    run: &mut Option<Run>,
    opcode: u8,
    content_len: usize,
    term: u8,
) {
    if let Some(active) = run.as_mut()
        && active.opcode == opcode
        && active.content_len == content_len
        && active.term == term
    {
        active.repeat += 1;
        return;
    }
    flush_run(fmt_stream, run);
    *run = Some(Run {
        opcode,
        content_len,
        term,
        repeat: 1,
    });
}

fn flush_run(fmt_stream: &mut Vec<u8>, run: &mut Option<Run>) {
    if let Some(active) = run.take() {
        fmt_stream.push(active.opcode);
        encode_varint(active.content_len as u64, fmt_stream);
        fmt_stream.push(active.term);
        encode_varint(active.repeat, fmt_stream);
    }
}

fn push_terminator(out: &mut Vec<u8>, term: u8) {
    match term {
        TERM_LF => out.push(b'\n'),
        TERM_CRLF => out.extend_from_slice(b"\r\n"),
        _ => {}
    }
}
