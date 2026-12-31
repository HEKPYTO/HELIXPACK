use std::borrow::Cow;
use std::fs;

use helixpack::archive::{Archive, Options, Selector};
use helixpack::codec::{CODEC_FASTA_STREAM_V1, CODEC_RAW, decode_block, encode_block};
use helixpack::error::Error;
use helixpack::format::{
    BLOCK_ENTRY_LEN, ContentKind, FOOTER_LEN, decode_block_entry, decode_footer, decode_varint,
    encode_varint,
};

fn first_block_codec(archive: &[u8]) -> u32 {
    let footer = decode_footer(&archive[archive.len() - FOOTER_LEN..]).expect("footer");
    let table_start = footer.block_table_offset as usize;
    let mut entry = [0u8; BLOCK_ENTRY_LEN];
    entry.copy_from_slice(&archive[table_start..table_start + BLOCK_ENTRY_LEN]);
    decode_block_entry(entry).codec_id
}

fn encode_payload(raw: &[u8]) -> (u32, Vec<u8>) {
    let (codec, stored) = encode_block(ContentKind::Fasta, raw);
    (codec, stored.into_owned())
}

#[test]
fn codec_v1_encodes_exact_payload_and_decodes() {
    let mut raw = Vec::new();
    raw.extend_from_slice(b">s\n");
    for _ in 0..10 {
        raw.extend_from_slice(b"ACGTACGT\n");
    }
    assert_eq!(raw.len(), 93);
    let (codec, payload) = encode_payload(&raw);
    assert_eq!(codec, CODEC_FASTA_STREAM_V1);
    let mut expected = vec![0x00, 20, 0x00, 0x09];
    expected.extend_from_slice(&[0xe4; 20]);
    expected.extend_from_slice(&[0x01, 0x03, b'>', b's', b'\n', 0x02, 0x08, 0x01, 0x0a]);
    assert_eq!(payload, expected);
    let decoded = decode_block(codec, &payload, raw.len() as u64, 0).expect("decode");
    assert_eq!(&decoded[..], &raw[..]);
}

#[test]
fn codec_v1_falls_back_to_raw_for_incompressible_blocks() {
    let raw = b">s\nACGTRYN\n";
    let (codec, stored) = encode_block(ContentKind::Fasta, raw);
    assert_eq!(codec, CODEC_RAW);
    assert!(matches!(stored, Cow::Borrowed(_)));
    assert_eq!(&stored[..], raw);
}

#[test]
fn codec_v1_padding_and_rna_alphabet() {
    let padded = [
        0x00, 0x02, 0x00, 0x09, 0xe4, 0x00, 0x01, 0x03, b'>', b's', b'\n', 0x02, 0x05, 0x01, 0x01,
    ];
    let decoded = decode_block(CODEC_FASTA_STREAM_V1, &padded, 9, 0).expect("padded decode");
    assert_eq!(&decoded[..], b">s\nACGTA\n");
    let mut bad_padding = padded;
    bad_padding[5] = 0x40;
    assert!(matches!(
        decode_block(CODEC_FASTA_STREAM_V1, &bad_padding, 9, 0),
        Err(Error::CorruptBlock { block: 0, .. })
    ));

    let rna = b">r\nACGUACGUACGUACGU\n";
    let (codec, payload) = encode_payload(rna);
    assert_eq!(codec, CODEC_FASTA_STREAM_V1);
    assert_eq!(payload[0], 1);
    let decoded = decode_block(codec, &payload, rna.len() as u64, 0).expect("rna decode");
    assert_eq!(&decoded[..], rna);
}

#[test]
fn codec_v1_rejects_malformed_payloads() {
    let mut raw = Vec::new();
    raw.extend_from_slice(b">s\n");
    for _ in 0..10 {
        raw.extend_from_slice(b"ACGTACGT\n");
    }
    let (codec, valid) = encode_payload(&raw);
    assert_eq!(codec, CODEC_FASTA_STREAM_V1);
    let raw_len = raw.len() as u64;

    let mut bad_alphabet = valid.clone();
    bad_alphabet[0] = 2;
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &bad_alphabet, raw_len, 0).is_err());

    let mut bad_opcode = valid.clone();
    bad_opcode[24] = 0x03;
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &bad_opcode, raw_len, 0).is_err());

    let mut bad_term = valid.clone();
    bad_term[31] = 3;
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &bad_term, raw_len, 0).is_err());

    let mut zero_repeat = valid.clone();
    zero_repeat[32] = 0;
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &zero_repeat, raw_len, 0).is_err());

    let mut bad_header = valid.clone();
    bad_header[26] = b'x';
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &bad_header, raw_len, 0).is_err());

    let mut empty_header = valid.clone();
    empty_header[25] = 0;
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &empty_header, raw_len, 0).is_err());

    let mut trailing = valid.clone();
    trailing.push(0);
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &trailing, raw_len, 0).is_err());

    let mut wrong_raw_len = valid.clone();
    wrong_raw_len[1] = 19;
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &wrong_raw_len, raw_len, 0).is_err());

    let canonical_exception = [
        0x00, 0x00, 0x02, 0x09, 0x00, b'A', 0x01, 0x03, b'>', b's', b'\n', 0x02, 0x01, 0x01, 0x01,
    ];
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &canonical_exception, 5, 0).is_err());

    let out_of_range = [
        0x00, 0x00, 0x02, 0x09, 0x01, b'N', 0x01, 0x03, b'>', b's', b'\n', 0x02, 0x00, 0x01, 0x01,
    ];
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &out_of_range, 4, 0).is_err());

    let non_minimal = [0x00, 0x80, 0x00, 0x00, 0x00];
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &non_minimal, 0, 0).is_err());

    let truncated_varint = [0x00, 0x80];
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &truncated_varint, 0, 0).is_err());

    let empty: [u8; 0] = [];
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &empty, 0, 0).is_err());
    assert!(decode_block(CODEC_RAW, b"abc", 4, 3).is_err());
    assert!(matches!(
        decode_block(9, b"abc", 3, 0),
        Err(Error::UnsupportedCodec(9))
    ));
}

#[test]
fn varint_boundaries_and_rejections() {
    for value in [0u64, 1, 127, 128, 16_383, 16_384, u32::MAX as u64, u64::MAX] {
        let mut encoded = Vec::new();
        encode_varint(value, &mut encoded);
        let (decoded, used) = decode_varint(&encoded).expect("decode varint");
        assert_eq!(decoded, value);
        assert_eq!(used, encoded.len());
    }
    assert!(decode_varint(&[0x80, 0x00]).is_err());
    assert!(decode_varint(&[0x80]).is_err());
    assert!(decode_varint(&[0xff; 10]).is_err());
    assert!(decode_varint(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02]).is_err());
    let max = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
    let (decoded, used) = decode_varint(&max).expect("max varint");
    assert_eq!(decoded, u64::MAX);
    assert_eq!(used, 10);
    let overlong = [
        0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00,
    ];
    assert!(decode_varint(&overlong).is_err());
}

#[test]
fn codec_v1_final_line_without_terminator_and_crlf_exceptions() {
    let final_vector = [
        0x00, 0x02, 0x00, 0x09, 0xe4, 0x00, 0x01, 0x03, b'>', b's', b'\n', 0x02, 0x05, 0x00, 0x01,
    ];
    let decoded = decode_block(CODEC_FASTA_STREAM_V1, &final_vector, 8, 0).expect("final line");
    assert_eq!(&decoded[..], b">s\nACGTA");

    let unterminated_repeat = [
        0x00, 0x00, 0x00, 0x09, 0x01, 0x03, b'>', b's', b'\n', 0x02, 0x00, 0x00, 0x02,
    ];
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &unterminated_repeat, 5, 0).is_err());

    let mut mid_unterminated = vec![0x00, 0x00, 0x00, 0x0d];
    mid_unterminated.extend_from_slice(&[0x01, 0x03, b'>', b's', b'\n']);
    mid_unterminated.extend_from_slice(&[0x02, 0x00, 0x00, 0x01]);
    mid_unterminated.extend_from_slice(&[0x02, 0x00, 0x01, 0x01]);
    assert!(decode_block(CODEC_FASTA_STREAM_V1, &mid_unterminated, 4, 0).is_err());

    let mut input = Vec::new();
    input.extend_from_slice(b">r\n");
    for _ in 0..100 {
        input.extend_from_slice(b"ACGTACGT\r\n");
    }
    input.extend_from_slice(b"ACGTNNNN");
    let (codec, payload) = encode_payload(&input);
    assert_eq!(codec, CODEC_FASTA_STREAM_V1);
    let decoded = decode_block(codec, &payload, input.len() as u64, 0).expect("crlf exceptions");
    assert_eq!(&decoded[..], &input[..]);
}

#[test]
fn codec_v1_rejects_huge_unterminated_line_without_panicking() {
    let mut fmt_stream = vec![0x01, 0x03, b'>', b's', b'\n', 0x02, 0x00, 0x01];
    encode_varint(u64::MAX - 3, &mut fmt_stream);
    let mut payload = vec![0x00, 0x00, 0x00, fmt_stream.len() as u8];
    payload.extend_from_slice(&fmt_stream);
    assert!(matches!(
        decode_block(CODEC_FASTA_STREAM_V1, &payload, u64::MAX, 4),
        Err(Error::CorruptBlock { block: 4, .. })
    ));
}

#[test]
fn codec_v1_roundtrip_corpus() {
    let cases: Vec<Vec<u8>> = vec![
        b">r\nACGTACGTACGTACGTACGTACGT\n".to_vec(),
        b">rna\nACGUACGUACGUACGUACGUACGU\n".to_vec(),
        b">r\r\nacgtryswkmbdhvn-.\r\nACGT\r\n\nACGT".to_vec(),
        b">one\nNNNNNNNNNN\nNNNNNNNNNN\n>two\nACGTACGTACGT\n".to_vec(),
        b">only header\n".to_vec(),
        b">r\nA\nAA\nAAA\nAAAA\nAAAAA\nAAAAAA\nAAAAAAA\nAAAAAAAA\n".to_vec(),
    ];
    let dir = tempfile::tempdir().expect("tempdir");
    for (index, input) in cases.iter().enumerate() {
        let mut produced = Vec::new();
        let summary =
            Archive::create(&input[..], &mut produced, Options::default()).expect("create");
        assert_eq!(summary.content_kind, ContentKind::Fasta);
        assert_eq!(summary.original_len, input.len() as u64);
        let path = dir.path().join(format!("case-{index}.hlx"));
        fs::write(&path, &produced).expect("write archive");
        let mut archive = Archive::open(&path).expect("open archive");
        archive.verify().expect("verify archive");
        let mut restored = Vec::new();
        archive.decompress_to(&mut restored).expect("decompress");
        assert_eq!(&restored, input);
        if archive.records().next().is_some() {
            let record = archive
                .read_record(Selector::Ordinal(0))
                .expect("first record");
            assert_eq!(record.first(), Some(&b'>'));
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
fn codec_v1_is_used_for_compressible_fasta_and_records_still_work() {
    let mut input = Vec::new();
    input.extend_from_slice(b">first description\n");
    let line = b"ACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGTACGT\n";
    for _ in 0..1000 {
        input.extend_from_slice(line);
    }
    input.extend_from_slice(b">second\nACGTRYACGT\n");
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(summary.block_count, 1);
    assert_eq!(first_block_codec(&produced), CODEC_FASTA_STREAM_V1);
    assert!(produced.len() < input.len() / 2);
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("compressible.hlx");
    fs::write(&path, &produced).expect("write archive");
    let mut archive = Archive::open(&path).expect("open archive");
    archive.verify().expect("verify archive");
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
    let first = archive
        .read_record(Selector::Name(b"first"))
        .expect("first record");
    let second = archive
        .read_record(Selector::Name(b"second"))
        .expect("second record");
    assert_eq!(second, b">second\nACGTRYACGT\n");
    assert_eq!(first.len() + second.len(), input.len());
    assert!(first.starts_with(b">first description\n"));
    assert_eq!(first.len(), 19 + line.len() * 1000);
}
