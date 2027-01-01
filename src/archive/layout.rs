use crate::codec;
use crate::error::{Error, try_push, try_reserve_exact};
use crate::format::{
    BLOCK_ENTRY_LEN, BlockEntry, ContentKind, FOOTER_LEN, Footer, HEADER_LEN, Header,
    MIN_ARCHIVE_LEN, RecordMeta, decode_block_entry, decode_footer, parse_header,
    parse_record_index,
};

pub const MAX_METADATA_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ArchiveSections {
    pub(crate) footer_offset: u64,
    pub(crate) table_len: usize,
    pub(crate) index_len: usize,
}

pub(crate) struct ArchiveMetadata {
    pub(crate) header: Header,
    pub(crate) footer: Footer,
    pub(crate) entries: Vec<BlockEntry>,
    pub(crate) data_offsets: Vec<u64>,
    pub(crate) records: Vec<RecordMeta>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlockOverlap {
    pub(crate) local_start: u64,
    pub(crate) local_end: u64,
}

pub(crate) fn footer_offset(file_len: u64) -> Result<u64, Error> {
    if file_len < MIN_ARCHIVE_LEN as u64 {
        return Err(Error::Truncated);
    }
    Ok(file_len - FOOTER_LEN as u64)
}

pub(crate) fn archive_sections(footer: &Footer, file_len: u64) -> Result<ArchiveSections, Error> {
    let footer_offset = footer_offset(file_len)?;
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
    let table_len =
        usize::try_from(table_len).map_err(|_| Error::InvalidLayout("block table too large"))?;
    let index_len =
        usize::try_from(index_len).map_err(|_| Error::InvalidLayout("record index too large"))?;
    let metadata_len = table_len
        .checked_add(index_len)
        .ok_or(Error::InvalidLayout("metadata exceeds resource limit"))?;
    if metadata_len > MAX_METADATA_BYTES {
        return Err(Error::InvalidLayout("metadata exceeds resource limit"));
    }
    Ok(ArchiveSections {
        footer_offset,
        table_len,
        index_len,
    })
}

pub(crate) fn validate_archive_metadata(
    header_bytes: &[u8; HEADER_LEN],
    table_bytes: &[u8],
    index_bytes: &[u8],
    footer_bytes: &[u8; FOOTER_LEN],
    file_len: u64,
) -> Result<ArchiveMetadata, Error> {
    let footer = decode_footer(footer_bytes)?;
    let header = parse_header(header_bytes)?;
    validate_decoded_archive_metadata(header, table_bytes, index_bytes, &footer, file_len)
}

pub(crate) fn validate_decoded_archive_metadata(
    header: Header,
    table_bytes: &[u8],
    index_bytes: &[u8],
    footer: &Footer,
    file_len: u64,
) -> Result<ArchiveMetadata, Error> {
    let sections = archive_sections(footer, file_len)?;
    if table_bytes.len() != sections.table_len || index_bytes.len() != sections.index_len {
        return Err(Error::InvalidLayout("metadata section length mismatch"));
    }
    let capacity = sections.table_len / BLOCK_ENTRY_LEN;
    let mut entries = Vec::new();
    let mut data_offsets = Vec::new();
    try_reserve_exact(&mut entries, capacity)?;
    try_reserve_exact(&mut data_offsets, capacity)?;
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
        try_push(&mut data_offsets, expected_data)?;
        expected_data = expected_data
            .checked_add(entry.stored_len)
            .ok_or(Error::InvalidLayout("block data offset overflow"))?;
        expected_source = expected_source
            .checked_add(entry.raw_len)
            .ok_or(Error::InvalidLayout("source offset overflow"))?;
        try_push(&mut entries, entry)?;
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
    let records = parse_record_index(index_bytes, footer.record_count, footer.original_len)?;
    if header.content_kind == ContentKind::Generic && !records.is_empty() {
        return Err(Error::InvalidLayout("generic archive has records"));
    }
    Ok(ArchiveMetadata {
        header,
        footer: *footer,
        entries,
        data_offsets,
        records,
    })
}

pub(crate) fn block_overlap(
    record_start: u64,
    record_end: u64,
    block_start: u64,
    block_end: u64,
) -> Option<BlockOverlap> {
    let overlap_start = record_start.max(block_start);
    let overlap_end = record_end.min(block_end);
    if overlap_start >= overlap_end {
        return None;
    }
    Some(BlockOverlap {
        local_start: overlap_start - block_start,
        local_end: overlap_end - block_start,
    })
}

pub(crate) fn select_overlap_slice(
    block_pos: u64,
    chunk_end: u64,
    local_start: u64,
    local_end: u64,
) -> Result<Option<(usize, usize)>, Error> {
    let take_start = block_pos.max(local_start);
    let take_end = chunk_end.min(local_end);
    if take_start >= take_end {
        return Ok(None);
    }
    let start = usize::try_from(take_start - block_pos)
        .map_err(|_| Error::InvalidLayout("offset too large"))?;
    let end = usize::try_from(take_end - block_pos)
        .map_err(|_| Error::InvalidLayout("offset too large"))?;
    Ok(Some((start, end)))
}
