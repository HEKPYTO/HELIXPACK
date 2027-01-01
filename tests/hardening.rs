use std::fs;
use std::io::{self, Write};

use helixpack::archive::{Archive, Options, Selector};
use helixpack::codec::{CODEC_FASTA_STREAM_V1, CODEC_FASTQ_STREAM_V1, decode_block};
use helixpack::error::Error;
use helixpack::format::{
    BlockEntry, ContentKind, FOOTER_LEN, Footer, HEADER_LEN, Header, RecordMeta, decode_footer,
    encode_block_entry, encode_footer, encode_header, encode_record_entry, encode_varint,
    metadata_crc32c,
};

const TERM_LF: u8 = 1;
const CHUNK_LIMIT: usize = 64 * 1024;

fn write_temp(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, bytes).expect("write temp file");
    path
}

fn build_archive(
    kind: ContentKind,
    blocks: &[(u32, u64, Vec<u8>)],
    records: &[RecordMeta],
    original_len: u64,
    digest: [u8; 32],
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&encode_header(Header { content_kind: kind }));
    let mut table = Vec::new();
    let mut source_offset = 0u64;
    for (codec_id, raw_len, stored) in blocks {
        let entry = BlockEntry {
            source_offset,
            raw_len: *raw_len,
            stored_len: stored.len() as u64,
            crc32c: crc32c::crc32c(stored),
            codec_id: *codec_id,
        };
        table.extend_from_slice(&encode_block_entry(&entry));
        out.extend_from_slice(stored);
        source_offset = source_offset
            .checked_add(*raw_len)
            .expect("source offset overflow");
    }
    let table_offset = out.len() as u64;
    out.extend_from_slice(&table);
    let index_offset = out.len() as u64;
    let mut index = Vec::new();
    for record in records {
        encode_record_entry(record, &mut index).expect("encode record");
    }
    out.extend_from_slice(&index);
    let footer_offset = out.len();
    let mut footer = Footer {
        metadata_crc32c: 0,
        block_table_offset: table_offset,
        block_count: blocks.len() as u64,
        record_index_offset: index_offset,
        record_count: records.len() as u64,
        original_len,
        digest,
    };
    let footer_bytes = encode_footer(&footer);
    let crc = metadata_crc32c(
        &out[..HEADER_LEN],
        &out[table_offset as usize..index_offset as usize],
        &out[index_offset as usize..footer_offset],
        &footer_bytes[12..],
    );
    footer.metadata_crc32c = crc;
    out.extend_from_slice(&encode_footer(&footer));
    out
}

fn fasta_payload(alphabet: u8, seq: &[u8], exc: &[u8], fmt: &[u8]) -> Vec<u8> {
    let mut payload = vec![alphabet];
    encode_varint(seq.len() as u64, &mut payload);
    encode_varint(exc.len() as u64, &mut payload);
    encode_varint(fmt.len() as u64, &mut payload);
    payload.extend_from_slice(seq);
    payload.extend_from_slice(exc);
    payload.extend_from_slice(fmt);
    payload
}

fn fastq_payload(
    alphabet: u8,
    quality_mode: u8,
    seq: &[u8],
    exc: &[u8],
    qual: &[u8],
    fmt: &[u8],
) -> Vec<u8> {
    let mut payload = vec![alphabet, quality_mode];
    encode_varint(seq.len() as u64, &mut payload);
    encode_varint(exc.len() as u64, &mut payload);
    encode_varint(qual.len() as u64, &mut payload);
    encode_varint(fmt.len() as u64, &mut payload);
    payload.extend_from_slice(seq);
    payload.extend_from_slice(exc);
    payload.extend_from_slice(qual);
    payload.extend_from_slice(fmt);
    payload
}

fn repeated_empty_line_fasta(repeat: u64) -> (Vec<u8>, Vec<u8>) {
    let mut fmt = Vec::new();
    fmt.push(0x01);
    encode_varint(3, &mut fmt);
    fmt.extend_from_slice(b">s\n");
    fmt.push(0x02);
    encode_varint(0, &mut fmt);
    fmt.push(TERM_LF);
    encode_varint(repeat, &mut fmt);
    let payload = fasta_payload(0, &[], &[], &fmt);
    let raw_len = 3 + repeat;
    let mut expected = b">s\n".to_vec();
    expected.resize(expected.len() + repeat as usize, b'\n');
    let digest = *blake3::hash(&expected).as_bytes();
    let records = vec![RecordMeta {
        source_offset: 0,
        source_len: raw_len,
        name: b"s".to_vec(),
    }];
    let archive = build_archive(
        ContentKind::Fasta,
        &[(CODEC_FASTA_STREAM_V1, raw_len, payload)],
        &records,
        raw_len,
        digest,
    );
    (archive, expected)
}

fn repeated_rle_fastq(repeat: u64) -> (Vec<u8>, Vec<u8>) {
    let seq_stream = vec![0u8; repeat.div_ceil(4) as usize];
    let mut qual_stream = Vec::new();
    encode_varint(repeat, &mut qual_stream);
    qual_stream.push(b'I');
    let mut fmt = Vec::new();
    fmt.push(0x01);
    encode_varint(3, &mut fmt);
    fmt.extend_from_slice(b"@r\n");
    fmt.push(0x02);
    encode_varint(1, &mut fmt);
    fmt.push(TERM_LF);
    encode_varint(repeat, &mut fmt);
    fmt.push(0x03);
    encode_varint(2, &mut fmt);
    fmt.extend_from_slice(b"+\n");
    fmt.push(0x04);
    encode_varint(1, &mut fmt);
    fmt.push(TERM_LF);
    encode_varint(repeat, &mut fmt);
    let payload = fastq_payload(0, 1, &seq_stream, &[], &qual_stream, &fmt);
    let raw_len = 3 + 2 * repeat + 2 + 2 * repeat;
    let mut expected = b"@r\n".to_vec();
    for _ in 0..repeat {
        expected.extend_from_slice(b"A\n");
    }
    expected.extend_from_slice(b"+\n");
    for _ in 0..repeat {
        expected.extend_from_slice(b"I\n");
    }
    assert_eq!(expected.len() as u64, raw_len);
    let digest = *blake3::hash(&expected).as_bytes();
    let records = vec![RecordMeta {
        source_offset: 0,
        source_len: raw_len,
        name: b"r".to_vec(),
    }];
    let archive = build_archive(
        ContentKind::Fastq,
        &[(CODEC_FASTQ_STREAM_V1, raw_len, payload)],
        &records,
        raw_len,
        digest,
    );
    (archive, expected)
}

struct ChunkLimitedWriter {
    bytes: Vec<u8>,
}

impl Write for ChunkLimitedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > CHUNK_LIMIT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "write chunk exceeds limit",
            ));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn assert_chunked_decompress(archive_bytes: &[u8], expected: &[u8]) {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "stream.hlx", archive_bytes);
    let mut archive = Archive::open(&path).expect("open archive");
    archive.verify().expect("verify archive");
    let mut writer = ChunkLimitedWriter { bytes: Vec::new() };
    archive
        .decompress_to(&mut writer)
        .expect("decompress archive");
    assert_eq!(writer.bytes, expected);
}

#[test]
fn read_record_rejects_huge_crafted_lengths() {
    let records = vec![RecordMeta {
        source_offset: 0,
        source_len: u64::MAX,
        name: Vec::new(),
    }];
    let archive_bytes = build_archive(
        ContentKind::Fasta,
        &[(CODEC_FASTA_STREAM_V1, u64::MAX, vec![0u8])],
        &records,
        u64::MAX,
        [0u8; 32],
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "huge-record.hlx", &archive_bytes);
    let mut archive = Archive::open(&path).expect("open crafted archive");
    assert!(matches!(
        archive.read_record(Selector::Ordinal(0)),
        Err(Error::InvalidLayout(_))
    ));
}

#[test]
fn verify_and_read_record_reject_huge_crafted_block_lengths() {
    let mut fmt = Vec::new();
    fmt.push(0x01);
    encode_varint(3, &mut fmt);
    fmt.extend_from_slice(b">s\n");
    fmt.push(0x02);
    encode_varint(0, &mut fmt);
    fmt.push(TERM_LF);
    encode_varint(u64::MAX - 3, &mut fmt);
    let payload = fasta_payload(0, &[], &[], &fmt);
    let records = vec![RecordMeta {
        source_offset: 0,
        source_len: 3,
        name: b"s".to_vec(),
    }];
    let archive_bytes = build_archive(
        ContentKind::Fasta,
        &[(CODEC_FASTA_STREAM_V1, u64::MAX, payload)],
        &records,
        u64::MAX,
        [0u8; 32],
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "huge-block.hlx", &archive_bytes);
    let mut archive = Archive::open(&path).expect("open crafted archive");
    assert!(matches!(
        archive.verify(),
        Err(Error::CorruptBlock { block: 0, .. })
    ));
    assert!(matches!(
        archive.read_record(Selector::Ordinal(0)),
        Err(Error::CorruptBlock { block: 0, .. })
    ));
}

#[test]
fn decompress_streams_repeated_fasta_runs_in_chunks() {
    let (archive_bytes, expected) = repeated_empty_line_fasta(200_000);
    assert_chunked_decompress(&archive_bytes, &expected);
}

#[test]
fn decompress_streams_repeated_rle_quality_in_chunks() {
    let (archive_bytes, expected) = repeated_rle_fastq(200_000);
    assert_chunked_decompress(&archive_bytes, &expected);
}

#[test]
fn decompress_rejects_changed_footer_digest_with_repaired_crc() {
    let input = b">s\nACGTACGTACGTACGT\n";
    let mut bytes = Vec::new();
    Archive::create(&input[..], &mut bytes, Options::default()).expect("create archive");
    let footer_offset = bytes.len() - FOOTER_LEN;
    let footer = decode_footer(&bytes[footer_offset..]).expect("decode footer");
    bytes[footer_offset + 52] ^= 0x01;
    let table_start = footer.block_table_offset as usize;
    let index_start = footer.record_index_offset as usize;
    let crc = metadata_crc32c(
        &bytes[..HEADER_LEN],
        &bytes[table_start..index_start],
        &bytes[index_start..footer_offset],
        &bytes[footer_offset + 12..],
    );
    bytes[footer_offset + 8..footer_offset + 12].copy_from_slice(&crc.to_le_bytes());
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "changed-digest.hlx", &bytes);
    let mut archive = Archive::open(&path).expect("open repaired archive");
    let mut output = Vec::new();
    assert!(matches!(
        archive.decompress_to(&mut output),
        Err(Error::DigestMismatch)
    ));
    assert_eq!(output, input);
}

#[test]
fn fasta_rejects_embedded_and_nonfinal_header_newlines() {
    let embedded_fmt = vec![0x01, 5, b'>', b'a', b'\n', b'x', b'\n'];
    let embedded = fasta_payload(0, &[], &[], &embedded_fmt);
    assert!(matches!(
        decode_block(CODEC_FASTA_STREAM_V1, &embedded, 5, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));

    let nonfinal_fmt = vec![0x01, 2, b'>', b'a', 0x02, 0, TERM_LF, 1];
    let nonfinal = fasta_payload(0, &[], &[], &nonfinal_fmt);
    assert!(matches!(
        decode_block(CODEC_FASTA_STREAM_V1, &nonfinal, 3, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));

    let final_lf_fmt = vec![0x01, 3, b'>', b's', b'\n'];
    let final_lf = fasta_payload(0, &[], &[], &final_lf_fmt);
    let decoded = decode_block(CODEC_FASTA_STREAM_V1, &final_lf, 3, 0).expect("final LF header");
    assert_eq!(&decoded[..], b">s\n");

    let final_no_lf_fmt = vec![0x01, 2, b'>', b's'];
    let final_no_lf = fasta_payload(0, &[], &[], &final_no_lf_fmt);
    let decoded = decode_block(CODEC_FASTA_STREAM_V1, &final_no_lf, 2, 0).expect("final header");
    assert_eq!(&decoded[..], b">s");
}

#[test]
fn codec_rejects_line_breaks_in_exception_and_quality_content() {
    let fasta_fmt = vec![0x01, 3, b'>', b's', b'\n', 0x02, 1, TERM_LF, 1];
    let exception = [0u8, b'\n'];
    let payload = fasta_payload(0, &[], &exception, &fasta_fmt);
    assert!(matches!(
        decode_block(CODEC_FASTA_STREAM_V1, &payload, 5, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));

    let fmt = vec![
        0x01, 3, b'@', b'r', b'\n', 0x02, 1, TERM_LF, 1, 0x03, 2, b'+', b'\n', 0x04, 1, TERM_LF, 1,
    ];
    let raw_quality = fastq_payload(0, 0, &[0x00], &[], b"\n", &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &raw_quality, 9, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));

    let rle_quality = fastq_payload(0, 1, &[0x00], &[], &[1, b'\n'], &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &rle_quality, 9, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));
}

#[test]
fn fasta_rejects_sequence_line_starting_with_header_marker() {
    let fmt = vec![0x01, 3, b'>', b's', b'\n', 0x02, 1, TERM_LF, 1];
    let exception = [0u8, b'>'];
    let payload = fasta_payload(0, &[], &exception, &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTA_STREAM_V1, &payload, 5, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));
}

#[test]
fn fastq_rejects_sequence_line_starting_with_separator_marker() {
    let fmt = vec![
        0x01, 3, b'@', b'r', b'\n', 0x02, 1, TERM_LF, 1, 0x03, 2, b'+', b'\n', 0x04, 1, TERM_LF, 1,
    ];
    for marker in *b"+-" {
        let exception = [0u8, marker];
        let payload = fastq_payload(0, 0, &[], &exception, b"I", &fmt);
        assert!(matches!(
            decode_block(CODEC_FASTQ_STREAM_V1, &payload, 9, 0),
            Err(Error::CorruptBlock { block: 0, .. })
        ));
    }
}
