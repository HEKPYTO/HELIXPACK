use crate::error::{
    Error, try_copy_slice, try_extend_from_slice, try_push_byte, try_reserve_exact,
};

pub const HEADER_MAGIC: [u8; 8] = *b"HLXPACK\0";
pub const FOOTER_MAGIC: [u8; 8] = *b"HLXPEND\0";
pub const FORMAT_MAJOR: u16 = 1;
pub const FORMAT_MINOR: u16 = 0;
pub const HEADER_LEN: usize = 24;
pub const FOOTER_LEN: usize = 84;
pub const BLOCK_ENTRY_LEN: usize = 32;
pub const RECORD_PREFIX_LEN: usize = 20;
pub const BLOCK_TARGET: usize = 8 * 1024 * 1024;
pub const MIN_ARCHIVE_LEN: usize = HEADER_LEN + FOOTER_LEN;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentKind {
    Generic,
    Fasta,
    Fastq,
}

impl ContentKind {
    pub fn as_u32(self) -> u32 {
        match self {
            ContentKind::Generic => 0,
            ContentKind::Fasta => 1,
            ContentKind::Fastq => 2,
        }
    }

    pub fn from_u32(value: u32) -> Result<Self, Error> {
        match value {
            0 => Ok(ContentKind::Generic),
            1 => Ok(ContentKind::Fasta),
            2 => Ok(ContentKind::Fastq),
            other => Err(Error::UnsupportedContentKind(other)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub content_kind: ContentKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockEntry {
    pub source_offset: u64,
    pub raw_len: u64,
    pub stored_len: u64,
    pub crc32c: u32,
    pub codec_id: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordMeta {
    pub source_offset: u64,
    pub source_len: u64,
    pub name: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Footer {
    pub metadata_crc32c: u32,
    pub block_table_offset: u64,
    pub block_count: u64,
    pub record_index_offset: u64,
    pub record_count: u64,
    pub original_len: u64,
    pub digest: [u8; 32],
}

pub fn encode_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if value == 0 {
            break;
        }
    }
}

pub fn decode_varint(bytes: &[u8]) -> Result<(u64, usize), &'static str> {
    let mut value = 0u64;
    let mut shift = 0u32;
    for (index, &byte) in bytes.iter().enumerate() {
        if index >= 10 {
            return Err("varint too long");
        }
        let low = u64::from(byte & 0x7f);
        if shift == 63 && low > 1 {
            return Err("varint overflow");
        }
        value |= low << shift;
        if byte & 0x80 == 0 {
            if index > 0 && byte == 0 {
                return Err("non-minimal varint");
            }
            return Ok((value, index + 1));
        }
        shift += 7;
    }
    Err("truncated varint")
}

pub fn encode_header(header: Header) -> [u8; HEADER_LEN] {
    let mut out = [0u8; HEADER_LEN];
    out[0..8].copy_from_slice(&HEADER_MAGIC);
    out[8..10].copy_from_slice(&FORMAT_MAJOR.to_le_bytes());
    out[10..12].copy_from_slice(&FORMAT_MINOR.to_le_bytes());
    out[12..16].copy_from_slice(&0u32.to_le_bytes());
    out[16..20].copy_from_slice(&header.content_kind.as_u32().to_le_bytes());
    out[20..24].copy_from_slice(&0u32.to_le_bytes());
    out
}

pub fn parse_header(bytes: &[u8]) -> Result<Header, Error> {
    if bytes.len() < HEADER_LEN {
        return Err(Error::Truncated);
    }
    if bytes[0..8] != HEADER_MAGIC {
        return Err(Error::InvalidMagic);
    }
    let major = u16::from_le_bytes([bytes[8], bytes[9]]);
    let minor = u16::from_le_bytes([bytes[10], bytes[11]]);
    if major != FORMAT_MAJOR || minor != FORMAT_MINOR {
        return Err(Error::UnsupportedVersion { major, minor });
    }
    let flags = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    if flags != 0 {
        return Err(Error::InvalidHeader("flags must be zero"));
    }
    let reserved = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if reserved != 0 {
        return Err(Error::InvalidHeader("reserved field must be zero"));
    }
    let kind_raw = u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let content_kind = ContentKind::from_u32(kind_raw)?;
    Ok(Header { content_kind })
}

pub fn encode_block_entry(entry: &BlockEntry) -> [u8; BLOCK_ENTRY_LEN] {
    let mut out = [0u8; BLOCK_ENTRY_LEN];
    out[0..8].copy_from_slice(&entry.source_offset.to_le_bytes());
    out[8..16].copy_from_slice(&entry.raw_len.to_le_bytes());
    out[16..24].copy_from_slice(&entry.stored_len.to_le_bytes());
    out[24..28].copy_from_slice(&entry.crc32c.to_le_bytes());
    out[28..32].copy_from_slice(&entry.codec_id.to_le_bytes());
    out
}

pub fn decode_block_entry(bytes: [u8; BLOCK_ENTRY_LEN]) -> BlockEntry {
    let u64_at = |offset: usize| -> u64 {
        u64::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ])
    };
    let u32_at = |offset: usize| -> u32 {
        u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ])
    };
    BlockEntry {
        source_offset: u64_at(0),
        raw_len: u64_at(8),
        stored_len: u64_at(16),
        crc32c: u32_at(24),
        codec_id: u32_at(28),
    }
}

pub fn encode_record_entry(record: &RecordMeta, out: &mut Vec<u8>) -> Result<(), Error> {
    let name_len = u32::try_from(record.name.len())
        .map_err(|_| Error::InvalidLayout("record name too long"))?;
    try_extend_from_slice(out, &record.source_offset.to_le_bytes())?;
    try_extend_from_slice(out, &record.source_len.to_le_bytes())?;
    try_extend_from_slice(out, &name_len.to_le_bytes())?;
    try_extend_from_slice(out, &record.name)?;
    Ok(())
}

pub(crate) fn try_encode_varint(mut value: u64, out: &mut Vec<u8>) -> Result<(), Error> {
    loop {
        let mut byte = (value & 0x7f) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
        }
        try_push_byte(out, byte)?;
        if value == 0 {
            break;
        }
    }
    Ok(())
}

pub fn parse_record_index(
    section: &[u8],
    record_count: u64,
    original_len: u64,
) -> Result<Vec<RecordMeta>, Error> {
    let count = usize::try_from(record_count)
        .map_err(|_| Error::InvalidLayout("record count too large"))?;
    let mut records = Vec::new();
    try_reserve_exact(&mut records, count.min(section.len() / RECORD_PREFIX_LEN))?;
    let mut cursor = 0usize;
    let mut previous_end = 0u64;
    for _ in 0..count {
        if section.len().saturating_sub(cursor) < RECORD_PREFIX_LEN {
            return Err(Error::InvalidLayout("record entry extends past index"));
        }
        let source_offset = read_u64(section, cursor)?;
        let source_len = read_u64(section, cursor + 8)?;
        let name_len = read_u32(section, cursor + 16)?;
        let name_len = usize::try_from(name_len)
            .map_err(|_| Error::InvalidLayout("record name overflows index"))?;
        cursor += RECORD_PREFIX_LEN;
        let name_end = cursor
            .checked_add(name_len)
            .ok_or(Error::InvalidLayout("record name overflows index"))?;
        if name_end > section.len() {
            return Err(Error::InvalidLayout("record name extends past index"));
        }
        if source_len == 0 {
            return Err(Error::InvalidLayout("record length must be positive"));
        }
        let source_end = source_offset
            .checked_add(source_len)
            .ok_or(Error::InvalidLayout("record bounds overflow"))?;
        if source_end > original_len {
            return Err(Error::InvalidLayout("record extends past original stream"));
        }
        if source_offset < previous_end {
            return Err(Error::InvalidLayout("records overlap or are unordered"));
        }
        let name = try_copy_slice(&section[cursor..name_end])?;
        cursor = name_end;
        previous_end = source_end;
        crate::error::try_push(
            &mut records,
            RecordMeta {
                source_offset,
                source_len,
                name,
            },
        )?;
    }
    if cursor != section.len() {
        return Err(Error::InvalidLayout("trailing bytes in record index"));
    }
    Ok(records)
}

pub fn encode_footer(footer: &Footer) -> [u8; FOOTER_LEN] {
    let mut out = [0u8; FOOTER_LEN];
    out[0..8].copy_from_slice(&FOOTER_MAGIC);
    out[8..12].copy_from_slice(&footer.metadata_crc32c.to_le_bytes());
    out[12..20].copy_from_slice(&footer.block_table_offset.to_le_bytes());
    out[20..28].copy_from_slice(&footer.block_count.to_le_bytes());
    out[28..36].copy_from_slice(&footer.record_index_offset.to_le_bytes());
    out[36..44].copy_from_slice(&footer.record_count.to_le_bytes());
    out[44..52].copy_from_slice(&footer.original_len.to_le_bytes());
    out[52..84].copy_from_slice(&footer.digest);
    out
}

pub fn decode_footer(bytes: &[u8]) -> Result<Footer, Error> {
    if bytes.len() != FOOTER_LEN {
        return Err(Error::Truncated);
    }
    if bytes[0..8] != FOOTER_MAGIC {
        return Err(Error::InvalidFooter("bad footer magic"));
    }
    let mut digest = [0u8; 32];
    digest.copy_from_slice(&bytes[52..84]);
    Ok(Footer {
        metadata_crc32c: read_u32(bytes, 8)?,
        block_table_offset: read_u64(bytes, 12)?,
        block_count: read_u64(bytes, 20)?,
        record_index_offset: read_u64(bytes, 28)?,
        record_count: read_u64(bytes, 36)?,
        original_len: read_u64(bytes, 44)?,
        digest,
    })
}

pub fn metadata_crc32c(
    header_bytes: &[u8],
    block_table_bytes: &[u8],
    record_index_bytes: &[u8],
    footer_tail: &[u8],
) -> u32 {
    let crc = crc32c::crc32c(header_bytes);
    let crc = crc32c::crc32c_append(crc, block_table_bytes);
    let crc = crc32c::crc32c_append(crc, record_index_bytes);
    crc32c::crc32c_append(crc, footer_tail)
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, Error> {
    let end = offset.checked_add(4).ok_or(Error::Truncated)?;
    let slice = bytes.get(offset..end).ok_or(Error::Truncated)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(bytes: &[u8], offset: usize) -> Result<u64, Error> {
    let end = offset.checked_add(8).ok_or(Error::Truncated)?;
    let slice = bytes.get(offset..end).ok_or(Error::Truncated)?;
    Ok(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}
