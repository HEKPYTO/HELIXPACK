use std::fs;
use std::path::PathBuf;

use helixpack::archive::{Archive, MAX_THREADS, Options, Selector};
use helixpack::error::Error;
use helixpack::format::{
    BLOCK_TARGET, ContentKind, FOOTER_LEN, HEADER_LEN, RecordMeta, decode_footer, metadata_crc32c,
};

fn vector_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("vectors")
        .join(name)
}

fn write_temp(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, bytes).expect("write temp file");
    path
}

fn open_and_verify(path: &std::path::Path) -> Result<(), Error> {
    let mut archive = Archive::open(path)?;
    archive.verify()?;
    Ok(())
}

#[test]
fn golden_vector_matches_exact_bytes() {
    let input = fs::read(vector_path("iupac.fa")).expect("read golden input");
    let golden = fs::read(vector_path("iupac.fa.hlx")).expect("read golden archive");
    assert_eq!(input.len(), 304);
    assert_eq!(golden.len(), 541);
    assert_eq!(
        blake3::hash(&input).to_hex().as_str(),
        "aa887d6d2e2af8cf64bad0607beb05c4e86756da954acdff60234ee30d992c75"
    );
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(produced, golden);
    assert_eq!(summary.content_kind, ContentKind::Fasta);
    assert_eq!(summary.original_len, 304);
    assert_eq!(summary.archive_len, 541);
    assert_eq!(summary.block_count, 1);
    assert_eq!(summary.record_count, 4);
}

#[test]
fn golden_records_and_read_access() {
    let mut archive = Archive::open(vector_path("iupac.fa.hlx")).expect("open");
    let report = archive.verify().expect("verify");
    assert_eq!(report.original_len, 304);
    assert_eq!(report.block_count, 1);
    assert_eq!(report.record_count, 4);
    let records: Vec<RecordMeta> = archive.records().collect();
    assert_eq!(
        records,
        vec![
            RecordMeta {
                source_offset: 0,
                source_len: 74,
                name: b"seq1".to_vec()
            },
            RecordMeta {
                source_offset: 74,
                source_len: 14,
                name: b"empty".to_vec()
            },
            RecordMeta {
                source_offset: 88,
                source_len: 61,
                name: b"seq3".to_vec()
            },
            RecordMeta {
                source_offset: 149,
                source_len: 155,
                name: b"seq4".to_vec()
            }
        ]
    );
    let input = fs::read(vector_path("iupac.fa")).expect("read golden input");
    let seq1 = archive.read_record(Selector::Name(b"seq1")).expect("seq1");
    assert_eq!(seq1, input[0..74]);
    let empty = archive
        .read_record(Selector::Ordinal(1))
        .expect("empty record");
    assert_eq!(empty, b">empty record\n");
    let seq3 = archive.read_record(Selector::Name(b"seq3")).expect("seq3");
    assert_eq!(
        seq3,
        b">seq3 mixed endings\r\nACGTRYACGTACGTACGTACGT\r\nacgtryswkmbdhvn\n"
    );
    let seq4 = archive.read_record(Selector::Ordinal(3)).expect("seq4");
    assert_eq!(seq4, input[149..304]);
    assert!(matches!(
        archive.read_record(Selector::Name(b"missing")),
        Err(Error::RecordNotFound)
    ));
    assert!(matches!(
        archive.read_record(Selector::Ordinal(4)),
        Err(Error::RecordNotFound)
    ));
}

#[test]
fn committed_corrupt_vectors_fail() {
    assert!(matches!(
        Archive::open(vector_path("iupac-flip-20.hlx")),
        Err(Error::CorruptMetadata)
    ));
    let opened = Archive::open(vector_path("iupac-flip-30.hlx"));
    match opened {
        Ok(mut archive) => assert!(matches!(
            archive.verify(),
            Err(Error::CorruptBlock { block: 0, .. })
        )),
        Err(err) => panic!("expected block corruption to open, got {err}"),
    }
    assert!(matches!(
        Archive::open(vector_path("iupac-truncated.hlx")),
        Err(Error::Truncated)
    ));
}

#[test]
fn every_byte_flip_is_detected() {
    let golden = fs::read(vector_path("iupac.fa.hlx")).expect("read golden archive");
    let dir = tempfile::tempdir().expect("tempdir");
    for offset in 0..golden.len() {
        let mut corrupted = golden.clone();
        corrupted[offset] ^= 0x01;
        let path = write_temp(&dir, "flipped.hlx", &corrupted);
        let outcome = open_and_verify(&path);
        assert!(
            outcome.is_err(),
            "byte flip at offset {offset} was not detected"
        );
    }
}

#[test]
fn every_truncation_is_detected() {
    let golden = fs::read(vector_path("iupac.fa.hlx")).expect("read golden archive");
    let dir = tempfile::tempdir().expect("tempdir");
    for length in 0..golden.len() {
        let path = write_temp(&dir, "truncated.hlx", &golden[..length]);
        let outcome = open_and_verify(&path);
        assert!(
            outcome.is_err(),
            "truncation to {length} bytes was not detected"
        );
    }
}

#[test]
fn record_index_mismatch_is_detected_after_metadata_crc_repair() {
    let golden = fs::read(vector_path("iupac.fa.hlx")).expect("read golden archive");
    let mut bytes = golden.clone();
    let footer_offset = bytes.len() - FOOTER_LEN;
    let footer = decode_footer(&bytes[footer_offset..]).expect("decode footer");
    let index_start = footer.record_index_offset as usize;
    assert_eq!(&bytes[index_start + 20..index_start + 24], b"seq1");
    bytes[index_start + 20] = b'x';
    let table_start = footer.block_table_offset as usize;
    let crc = metadata_crc32c(
        &bytes[..HEADER_LEN],
        &bytes[table_start..index_start],
        &bytes[index_start..footer_offset],
        &bytes[footer_offset + 12..],
    );
    bytes[footer_offset + 8..footer_offset + 12].copy_from_slice(&crc.to_le_bytes());
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "bad-index.hlx", &bytes);
    let mut archive = Archive::open(&path).expect("open structurally valid archive");
    assert!(matches!(
        archive.verify(),
        Err(Error::RecordIndexMismatch(_))
    ));
}

#[test]
fn empty_and_generic_roundtrip_and_determinism() {
    let mut empty_archive = Vec::new();
    let summary =
        Archive::create(&[][..], &mut empty_archive, Options::default()).expect("empty create");
    assert_eq!(summary.content_kind, ContentKind::Generic);
    assert_eq!(summary.original_len, 0);
    assert_eq!(summary.block_count, 0);
    assert_eq!(summary.record_count, 0);
    assert_eq!(empty_archive.len(), 108);
    let dir = tempfile::tempdir().expect("tempdir");
    let empty_path = write_temp(&dir, "empty.hlx", &empty_archive);
    let mut archive = Archive::open(&empty_path).expect("open empty");
    let report = archive.verify().expect("verify empty");
    assert_eq!(report.original_len, 0);
    let mut restored = Vec::new();
    archive
        .decompress_to(&mut restored)
        .expect("decompress empty");
    assert!(restored.is_empty());

    let input: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let mut archive_one = Vec::new();
    let summary = Archive::create(
        &input[..],
        &mut archive_one,
        Options {
            content_kind: None,
            threads: 1,
        },
    )
    .expect("create generic");
    assert_eq!(summary.content_kind, ContentKind::Generic);
    let mut archive_four = Vec::new();
    Archive::create(
        &input[..],
        &mut archive_four,
        Options {
            content_kind: None,
            threads: 4,
        },
    )
    .expect("create generic threads");
    assert_eq!(archive_one, archive_four);
    let path = write_temp(&dir, "generic.hlx", &archive_one);
    let mut archive = Archive::open(&path).expect("open generic");
    archive.verify().expect("verify generic");
    let mut restored = Vec::new();
    archive
        .decompress_to(&mut restored)
        .expect("decompress generic");
    assert_eq!(restored, input);

    let mut fasta_override = Vec::new();
    let summary = Archive::create(
        &b"ACGT\n"[..],
        &mut fasta_override,
        Options {
            content_kind: Some(ContentKind::Fasta),
            threads: 1,
        },
    )
    .expect("create fasta override");
    assert_eq!(summary.content_kind, ContentKind::Fasta);
    assert_eq!(summary.record_count, 0);
    let path = write_temp(&dir, "override.hlx", &fasta_override);
    open_and_verify(&path).expect("verify fasta override");
}

#[test]
fn invalid_thread_counts_are_rejected() {
    let input = b">seq\nACGT\n";
    let expected = format!("threads must be between 1 and {MAX_THREADS}");
    for threads in [0, MAX_THREADS + 1] {
        let mut produced = Vec::new();
        let err = Archive::create(
            &input[..],
            &mut produced,
            Options {
                content_kind: None,
                threads,
            },
        )
        .expect_err("invalid threads");
        assert!(produced.is_empty());
        assert_eq!(err.to_string(), expected);
        assert!(matches!(err, Error::Usage(_)));
    }
    let mut at_max = Vec::new();
    Archive::create(
        &input[..],
        &mut at_max,
        Options {
            content_kind: None,
            threads: MAX_THREADS,
        },
    )
    .expect("max threads");
    let mut default = Vec::new();
    Archive::create(&input[..], &mut default, Options::default()).expect("default threads");
    assert_eq!(at_max, default);
}

#[test]
fn multi_block_fasta_roundtrip() {
    let mut input = Vec::with_capacity(BLOCK_TARGET + 64);
    input.extend_from_slice(b">synthetic multi block\n");
    let line = b"ACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT\n";
    while input.len() <= BLOCK_TARGET {
        input.extend_from_slice(line);
    }
    let mut produced = Vec::new();
    let summary = Archive::create(
        &input[..],
        &mut produced,
        Options {
            content_kind: None,
            threads: 1,
        },
    )
    .expect("create");
    assert!(summary.block_count >= 2);
    assert_eq!(summary.record_count, 1);
    for threads in [2, 4, 8] {
        let mut threaded = Vec::new();
        let threaded_summary = Archive::create(
            &input[..],
            &mut threaded,
            Options {
                content_kind: None,
                threads,
            },
        )
        .expect("create threaded");
        assert_eq!(threaded_summary.block_count, summary.block_count);
        assert_eq!(threaded, produced);
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "multi.hlx", &produced);
    let mut archive = Archive::open(&path).expect("open multi");
    archive.verify().expect("verify multi");
    let mut restored = Vec::new();
    archive
        .decompress_to(&mut restored)
        .expect("decompress multi");
    assert_eq!(restored, input);
    let record = archive.read_record(Selector::Ordinal(0)).expect("record");
    assert_eq!(record, input);
}

#[test]
fn multi_block_generic_thread_counts_are_identical() {
    let input: Vec<u8> = (0..=255u8).cycle().take(BLOCK_TARGET + 4096).collect();
    let mut produced = Vec::new();
    let summary = Archive::create(
        &input[..],
        &mut produced,
        Options {
            content_kind: None,
            threads: 1,
        },
    )
    .expect("create serial");
    assert_eq!(summary.content_kind, ContentKind::Generic);
    assert!(summary.block_count >= 2);
    for threads in [2, 4, 8] {
        let mut threaded = Vec::new();
        let threaded_summary = Archive::create(
            &input[..],
            &mut threaded,
            Options {
                content_kind: None,
                threads,
            },
        )
        .expect("create threaded");
        assert_eq!(threaded_summary.block_count, summary.block_count);
        assert_eq!(threaded, produced);
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "generic-threads.hlx", &produced);
    let mut archive = Archive::open(&path).expect("open generic");
    archive.verify().expect("verify generic");
    let mut restored = Vec::new();
    archive
        .decompress_to(&mut restored)
        .expect("decompress generic");
    assert_eq!(restored, input);
}

struct SmallChunkReader<'a> {
    data: &'a [u8],
    offset: usize,
}

impl std::io::Read for SmallChunkReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let remaining = self.data.len() - self.offset;
        if remaining == 0 || buf.is_empty() {
            return Ok(0);
        }
        let step = 1 + (self.offset % 7);
        let n = buf.len().min(step).min(remaining);
        buf[..n].copy_from_slice(&self.data[self.offset..self.offset + n]);
        self.offset += n;
        Ok(n)
    }
}

#[test]
fn chunked_generic_reader_matches_slice_input() {
    let input: Vec<u8> = (0..=255u8).cycle().take(BLOCK_TARGET + 17).collect();
    let mut expected = Vec::new();
    let expected_summary = Archive::create(
        &input[..],
        &mut expected,
        Options {
            content_kind: None,
            threads: 1,
        },
    )
    .expect("create slice");
    assert_eq!(expected_summary.content_kind, ContentKind::Generic);
    assert_eq!(expected_summary.block_count, 2);
    let mut produced = Vec::new();
    let summary = Archive::create(
        SmallChunkReader {
            data: &input[..],
            offset: 0,
        },
        &mut produced,
        Options {
            content_kind: None,
            threads: 1,
        },
    )
    .expect("create chunked");
    assert_eq!(summary, expected_summary);
    assert_eq!(produced, expected);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = write_temp(&dir, "chunked.hlx", &produced);
    let mut archive = Archive::open(&path).expect("open chunked");
    archive.verify().expect("verify chunked");
    let mut restored = Vec::new();
    archive
        .decompress_to(&mut restored)
        .expect("decompress chunked");
    assert_eq!(restored, input);
}
