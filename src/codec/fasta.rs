use crate::error::{
    Error, allocation_error, try_extend_from_slice, try_push_byte, try_reserve_exact,
};
use crate::format::try_encode_varint;

use super::{
    BasePacker, Emitter, OP_HEADER, OP_SEQ_RUN, SequenceReader, TERM_CRLF, TERM_LF, TERM_NONE,
    block_error, canonical_code, find_line_end, parse_exceptions, read_varint, split_terminator,
    to_usize, validate_sequence_streams,
};

pub(super) fn encode(raw: &[u8]) -> Result<Vec<u8>, Error> {
    let (t_count, u_count) = count_rna_markers(raw);
    let alphabet = if u_count > t_count { 1u8 } else { 0u8 };

    let mut seq_stream = Vec::new();
    try_reserve_exact(&mut seq_stream, raw.len().div_ceil(4))?;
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
            flush_run(&mut fmt_stream, &mut run)?;
            try_push_byte(&mut fmt_stream, OP_HEADER)?;
            try_encode_varint(line.len() as u64, &mut fmt_stream)?;
            try_extend_from_slice(&mut fmt_stream, line)?;
        } else {
            let (content_len, term) = split_terminator(line);
            let content = &line[..content_len];
            if let Some(active) = run.as_mut()
                && active.content_len == content_len
                && active.term == term
            {
                active.repeat += 1;
            } else {
                flush_run(&mut fmt_stream, &mut run)?;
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
                    try_encode_varint(pending_delta, &mut exceptions)?;
                    try_push_byte(&mut exceptions, byte)?;
                    pending_delta = 0;
                }
            }
        }
        position = line_end;
    }
    flush_run(&mut fmt_stream, &mut run)?;
    packer.finish(&mut seq_stream);
    if packer.failed() {
        return Err(allocation_error());
    }

    let total = seq_stream
        .len()
        .checked_add(exceptions.len())
        .and_then(|value| value.checked_add(fmt_stream.len()))
        .and_then(|value| value.checked_add(24))
        .ok_or_else(allocation_error)?;
    let mut payload = Vec::new();
    try_reserve_exact(&mut payload, total)?;
    try_push_byte(&mut payload, alphabet)?;
    try_encode_varint(seq_stream.len() as u64, &mut payload)?;
    try_encode_varint(exceptions.len() as u64, &mut payload)?;
    try_encode_varint(fmt_stream.len() as u64, &mut payload)?;
    try_extend_from_slice(&mut payload, &seq_stream)?;
    try_extend_from_slice(&mut payload, &exceptions)?;
    try_extend_from_slice(&mut payload, &fmt_stream)?;
    Ok(payload)
}

pub(super) fn decode_stream(
    stored: &[u8],
    raw_len: u64,
    block_index: u64,
    sink: &mut dyn FnMut(&[u8]) -> Result<(), Error>,
) -> Result<(), Error> {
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
    let canonical_count = validate_sequence_streams(
        seq_stream,
        total_content,
        exceptions.len() as u64,
        block_index,
    )?;
    let mut emitter = Emitter::new(sink, raw_len, block_index)?;
    let mut fmt_cursor = 0usize;
    let mut content_index = 0u64;
    let mut sequence = SequenceReader::new(seq_stream, &exceptions, alphabet, block_index);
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
                        if first == b'>' {
                            return Err(block_error(
                                block_index,
                                "sequence line starts with header marker",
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
            _ => return Err(block_error(block_index, "invalid formatting opcode")),
        }
    }
    if content_index != total_content
        || sequence.canonical_consumed() != canonical_count
        || sequence.exceptions_consumed() != exceptions.len()
    {
        return Err(block_error(block_index, "stream consumption mismatch"));
    }
    emitter.finish()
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
                match literal.iter().position(|&byte| byte == b'\n') {
                    Some(position) if position != literal.len() - 1 => {
                        return Err(block_error(
                            block_index,
                            "header literal contains embedded line break",
                        ));
                    }
                    None if end != fmt_stream.len() => {
                        return Err(block_error(block_index, "unterminated header is not final"));
                    }
                    _ => {}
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

fn flush_run(fmt_stream: &mut Vec<u8>, run: &mut Option<SeqRun>) -> Result<(), Error> {
    if let Some(active) = run.take() {
        try_push_byte(fmt_stream, OP_SEQ_RUN)?;
        try_encode_varint(active.content_len as u64, fmt_stream)?;
        try_push_byte(fmt_stream, active.term)?;
        try_encode_varint(active.repeat, fmt_stream)?;
    }
    Ok(())
}
