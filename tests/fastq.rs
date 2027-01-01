use std::fs;
use std::path::PathBuf;

use helixpack::archive::{Archive, Options, Selector};
use helixpack::codec::{CODEC_FASTQ_STREAM_V1, decode_block, encode_block};
use helixpack::error::Error;
use helixpack::format::{
    BLOCK_ENTRY_LEN, BLOCK_TARGET, ContentKind, FOOTER_LEN, decode_block_entry, decode_footer,
    encode_varint,
};

fn vector_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("vectors")
        .join(name)
}

fn encode_payload(raw: &[u8]) -> (u32, Vec<u8>) {
    let (codec, stored) = encode_block(ContentKind::Fastq, raw);
    (codec, stored.into_owned())
}

fn make_payload(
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

fn first_block_codec(archive: &[u8]) -> u32 {
    let footer = decode_footer(&archive[archive.len() - FOOTER_LEN..]).expect("footer");
    let table_start = footer.block_table_offset as usize;
    let mut entry = [0u8; BLOCK_ENTRY_LEN];
    entry.copy_from_slice(&archive[table_start..table_start + BLOCK_ENTRY_LEN]);
    decode_block_entry(entry).codec_id
}

#[test]
fn fastq_codec_exact_payload_and_decode() {
    let raw = b"@r\nACGTACGTACGTACGT\n+\nIIIIIIIIIIIIIIII\n";
    let (codec, payload) = encode_payload(raw);
    assert_eq!(codec, CODEC_FASTQ_STREAM_V1);
    assert_eq!(payload[0], 0);
    assert_eq!(payload[1], 1);
    let mut expected = vec![0x00, 0x01, 0x04, 0x00, 0x02, 0x11];
    expected.extend_from_slice(&[0xe4, 0xe4, 0xe4, 0xe4]);
    expected.extend_from_slice(&[0x10, b'I']);
    expected.extend_from_slice(&[
        0x01, 0x03, b'@', b'r', b'\n', 0x02, 0x10, 0x01, 0x01, 0x03, 0x02, b'+', b'\n', 0x04, 0x10,
        0x01, 0x01,
    ]);
    assert_eq!(payload, expected);
    let decoded = decode_block(codec, &payload, raw.len() as u64, 0).expect("decode FASTQ payload");
    assert_eq!(&decoded[..], raw);
}

#[test]
fn fastq_quality_mode_selects_raw_when_rle_is_not_smaller() {
    let mut raw = Vec::new();
    let mut quality = Vec::new();
    for index in 0..40 {
        quality.push(33 + (index % 80) as u8);
    }
    for _ in 0..10 {
        raw.extend_from_slice(b"@r\n");
        raw.extend_from_slice(b"ACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT\n");
        raw.extend_from_slice(b"+\n");
        raw.extend_from_slice(&quality);
        raw.push(b'\n');
    }
    let (codec, payload) = encode_payload(&raw);
    assert_eq!(codec, CODEC_FASTQ_STREAM_V1);
    assert_eq!(payload[1], 0);
    let decoded = decode_block(codec, &payload, raw.len() as u64, 0).expect("decode raw quality");
    assert_eq!(&decoded[..], &raw[..]);
}

#[test]
fn fastq_roundtrip_corpus_and_records() {
    let cases: Vec<Vec<u8>> = vec![
        b"@r1 desc\nACGTRYSWKMBDHVNacgtryswkmbdhvn-.\n+\n!\"#$%&'()*+,-./0123456789:;<=>?@\n"
            .to_vec(),
        b"@r1\nACGT\nACGT\n+r1\nIIII\nIIII\n".to_vec(),
        b"@wrap\nACGT\nRYSW\nacgt\n+\nIIII\nIIII\nIIII\n".to_vec(),
        b"@r1\r\nACGTACGT\r\n+\r\nIIIIIIII\r\n".to_vec(),
        b"@a\nACGTACGTACGTACGT\n+\nIIIIIIIIIIIIIIII\n@b\nACGT\n-\n!!!!\n".to_vec(),
        b"@empty\n\n+\n\n@last\nACGU\n+\nIIII".to_vec(),
        b"@r1\nACGTACGTACGTACGT\n+\nIIIIIIIIIIIIIIII\n@r2\nACGTACGT\n+\nIIIIIIII\nmalformed trailing bytes\n".to_vec(),
        b"@not a fastq\nthis does not parse\n".to_vec(),
    ];
    let dir = tempfile::tempdir().expect("tempdir");
    for (index, input) in cases.iter().enumerate() {
        let mut produced = Vec::new();
        let summary =
            Archive::create(&input[..], &mut produced, Options::default()).expect("create");
        assert_eq!(summary.content_kind, ContentKind::Fastq);
        assert_eq!(summary.original_len, input.len() as u64);
        let path = dir.path().join(format!("case-{index}.hlx"));
        fs::write(&path, &produced).expect("write");
        let mut archive = Archive::open(&path).expect("open");
        archive.verify().expect("verify");
        let mut restored = Vec::new();
        archive.decompress_to(&mut restored).expect("decompress");
        assert_eq!(&restored, input);
        let records: Vec<_> = archive.records().collect();
        for (ordinal, record) in records.iter().enumerate() {
            let bytes = archive
                .read_record(Selector::Ordinal(ordinal as u64))
                .expect("ordinal record");
            assert_eq!(bytes.len() as u64, record.source_len);
            assert_eq!(
                &bytes[..],
                &input[record.source_offset as usize..][..record.source_len as usize]
            );
            assert_eq!(bytes.first(), Some(&b'@'));
            let by_name = archive
                .read_record(Selector::Name(&record.name))
                .expect("name record");
            assert_eq!(by_name, bytes);
        }
        let mut threads = Vec::new();
        Archive::create(
            &input[..],
            &mut threads,
            Options {
                content_kind: None,
                threads: 4,
            },
        )
        .expect("create threads");
        assert_eq!(produced, threads);
    }
}

#[test]
fn fastq_minus_separator_roundtrips_and_indexes() {
    let mut input = b"@r1\n".to_vec();
    input.extend_from_slice(&[b'A'; 100]);
    input.extend_from_slice(b"\n-\n");
    input.extend_from_slice(&[b'I'; 100]);
    input.push(b'\n');
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(summary.record_count, 1);
    assert_eq!(first_block_codec(&produced), CODEC_FASTQ_STREAM_V1);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("minus.hlx");
    fs::write(&path, &produced).expect("write");
    let mut archive = Archive::open(&path).expect("open");
    archive.verify().expect("verify");
    let record = archive.read_record(Selector::Ordinal(0)).expect("record");
    assert_eq!(record, input);
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
}

#[test]
fn fastq_roundtrips_every_printable_quality_character() {
    let seq = b"ACGTRYSWKMBDHVNacgtryswkmbdhvn-.ACGTRYSWKMBDHVNacgtryswkmbdhvn-.ACGTRYSWKMBDHVNacgtryswkmbdhvT";
    assert_eq!(seq.len(), 94);
    let mut input = b"@all\n".to_vec();
    input.extend_from_slice(seq);
    input.extend_from_slice(b"\n+\n!");
    input.extend_from_slice(
        b"\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~",
    );
    input.push(b'\n');
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(summary.record_count, 1);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("printable.hlx");
    fs::write(&path, &produced).expect("write");
    let mut archive = Archive::open(&path).expect("open");
    archive.verify().expect("verify");
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
    let record = archive.read_record(Selector::Ordinal(0)).expect("record");
    assert_eq!(record, input);
}

#[test]
fn fastq_compressed_archive_uses_codec_two_and_records() {
    let mut input = Vec::new();
    let seq = b"ACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT";
    let mut quality = vec![b'I'; seq.len()];
    quality[0] = b'#';
    quality[40] = b'#';
    for index in 0..2000 {
        input.extend_from_slice(format!("@read{index}").as_bytes());
        input.push(b'\n');
        input.extend_from_slice(seq);
        input.push(b'\n');
        input.extend_from_slice(b"+\n");
        input.extend_from_slice(&quality);
        input.push(b'\n');
    }
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(summary.content_kind, ContentKind::Fastq);
    assert_eq!(summary.record_count, 2000);
    assert_eq!(first_block_codec(&produced), CODEC_FASTQ_STREAM_V1);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("fastq.hlx");
    fs::write(&path, &produced).expect("write");
    let mut archive = Archive::open(&path).expect("open");
    archive.verify().expect("verify");
    let record = archive
        .read_record(Selector::Name(b"read1999"))
        .expect("record");
    assert!(record.starts_with(b"@read1999\n"));
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
}

#[test]
fn fastq_multi_block_roundtrip_and_ordinal_access() {
    let mut input = Vec::with_capacity(9 * 1024 * 1024);
    let seq = vec![b'A'; 300];
    let qual = vec![b'I'; 300];
    for index in 0..15_000 {
        input.extend_from_slice(format!("@r{index}\n").as_bytes());
        input.extend_from_slice(&seq);
        input.push(b'\n');
        input.extend_from_slice(b"+\n");
        input.extend_from_slice(&qual);
        input.push(b'\n');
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
    assert_eq!(summary.record_count, 15_000);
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
    let path = dir.path().join("multi.hlx");
    fs::write(&path, &produced).expect("write");
    let mut archive = Archive::open(&path).expect("open");
    archive.verify().expect("verify");
    let record = archive
        .read_record(Selector::Ordinal(12_345))
        .expect("record");
    assert!(record.starts_with(b"@r12345\n"));
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
}

#[test]
fn fastq_malformed_fallback_multi_block_threads_are_identical() {
    let mut input = b"@broken\n".to_vec();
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
    .expect("create serial");
    assert_eq!(summary.content_kind, ContentKind::Fastq);
    assert!(summary.block_count >= 2);
    assert_eq!(summary.record_count, 0);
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
    let path = dir.path().join("malformed-fallback.hlx");
    fs::write(&path, &produced).expect("write archive");
    let mut archive = Archive::open(&path).expect("open archive");
    archive.verify().expect("verify archive");
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
}

#[test]
fn fastq_rejects_malformed_payloads() {
    let raw = b"@r\nACGTACGTACGTACGT\n+\nIIIIIIIIIIIIIIII\n";
    let (codec, valid) = encode_payload(raw);
    assert_eq!(codec, CODEC_FASTQ_STREAM_V1);
    let raw_len = raw.len() as u64;

    let mut bad_alphabet = valid.clone();
    bad_alphabet[0] = 2;
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &bad_alphabet, raw_len, 0).is_err());

    let mut bad_quality_mode = valid.clone();
    bad_quality_mode[1] = 2;
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &bad_quality_mode, raw_len, 0).is_err());

    let mut header_prefix = valid.clone();
    header_prefix[14] = b'x';
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &header_prefix, raw_len, 0).is_err());

    let mut bad_plus = valid.clone();
    bad_plus[23] = b'x';
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &bad_plus, raw_len, 0).is_err());

    let mut bad_opcode = valid.clone();
    bad_opcode[12] = 0x09;
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &bad_opcode, raw_len, 0).is_err());

    let mut bad_term = valid.clone();
    bad_term[19] = 3;
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &bad_term, raw_len, 0).is_err());

    let mut zero_repeat = valid.clone();
    zero_repeat[20] = 0;
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &zero_repeat, raw_len, 0).is_err());

    let mut trailing = valid.clone();
    trailing.push(0);
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &trailing, raw_len, 0).is_err());

    let fmt = vec![
        0x01, 0x03, b'@', b'r', b'\n', 0x02, 0x02, 0x01, 0x01, 0x03, 0x02, b'-', b'\n', 0x04, 0x02,
        0x01, 0x01,
    ];
    let rle_zero = make_payload(0, 1, &[0x00], &[], &[0x00, b'I'], &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &rle_zero, 11, 0),
        Err(Error::CorruptBlock {
            reason: "zero quality run",
            ..
        })
    ));
    let rle_adjacent = make_payload(0, 1, &[0x00], &[], &[1, b'I', 1, b'I'], &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &rle_adjacent, 11, 0),
        Err(Error::CorruptBlock {
            reason: "adjacent equal quality runs",
            ..
        })
    ));
    let rle_short = make_payload(0, 1, &[0x00], &[], &[1, b'I'], &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &rle_short, 11, 0),
        Err(Error::CorruptBlock {
            reason: "quality stream length mismatch",
            ..
        })
    ));
    let rle_long = make_payload(0, 1, &[0x00], &[], &[3, b'I'], &fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &rle_long, 11, 0),
        Err(Error::CorruptBlock {
            reason: "quality run exceeds content",
            ..
        })
    ));

    let fmt_header = vec![0x01, 0x03, b'@', b'r', b'\n'];
    let lone_header = make_payload(0, 0, &[], &[], &[], &fmt_header);
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &lone_header, 3, 0).is_err());

    let fmt_embedded = vec![0x01, 0x05, b'@', b'r', b'\n', b'x', b'\n'];
    let embedded_lf = make_payload(0, 0, &[], &[], &[], &fmt_embedded);
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &embedded_lf, 5, 0).is_err());

    let fmt_no_separator = vec![0x01, 0x03, b'@', b'r', b'\n', 0x04, 0x00, 0x01, 0x01];
    let no_separator = make_payload(0, 0, &[], &[], &[], &fmt_no_separator);
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &no_separator, 4, 0).is_err());

    let fmt_empty_quality_repeat = vec![
        0x01, 0x03, b'@', b'r', b'\n', 0x03, 0x02, b'-', b'\n', 0x04, 0x00, 0x01, 0x02,
    ];
    let empty_repeat = make_payload(0, 0, &[], &[], &[], &fmt_empty_quality_repeat);
    assert!(decode_block(CODEC_FASTQ_STREAM_V1, &empty_repeat, 7, 0).is_err());

    let mut huge_fmt = vec![0x01, 0x03, b'@', b'r', b'\n', 0x04, 0x00, 0x01];
    encode_varint(u64::MAX - 3, &mut huge_fmt);
    let huge_payload = make_payload(0, 0, &[], &[], &[], &huge_fmt);
    assert!(matches!(
        decode_block(CODEC_FASTQ_STREAM_V1, &huge_payload, u64::MAX, 5),
        Err(Error::CorruptBlock { block: 5, .. })
    ));
    assert!(matches!(
        decode_block(99, b"abc", 3, 0),
        Err(Error::UnsupportedCodec(99))
    ));
}

#[test]
fn fastq_golden_vector_and_list() {
    let input = fs::read(vector_path("mini.fq")).expect("read golden fastq");
    let golden = fs::read(vector_path("mini.fq.hlx")).expect("read golden archive");
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(produced, golden);
    assert_eq!(summary.content_kind, ContentKind::Fastq);
    assert_eq!(summary.record_count, 4);
    assert_eq!(summary.original_len, input.len() as u64);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("mini.fq.hlx");
    fs::write(&path, &golden).expect("write");
    let mut archive = Archive::open(&path).expect("open");
    archive.verify().expect("verify");
    let names: Vec<Vec<u8>> = archive.records().map(|record| record.name).collect();
    assert_eq!(
        names,
        vec![
            b"r1".to_vec(),
            b"r2".to_vec(),
            b"r4".to_vec(),
            b"r3".to_vec()
        ]
    );
    assert_eq!(
        archive.read_record(Selector::Name(b"r4")).expect("r4"),
        b"@r4 empty\n\n+\n\n"
    );
    assert!(matches!(
        archive.read_record(Selector::Name(b"missing")),
        Err(Error::RecordNotFound)
    ));
}
