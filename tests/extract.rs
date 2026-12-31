use std::fs;

use helixpack::archive::{Archive, Options, Selector};
use helixpack::error::Error;
use helixpack::format::{
    BLOCK_ENTRY_LEN, BLOCK_TARGET, FOOTER_LEN, HEADER_LEN, decode_block_entry, decode_footer,
};

fn write_archive(dir: &tempfile::TempDir, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.path().join(name);
    fs::write(&path, bytes).expect("write archive");
    path
}

fn assert_all_records_match_input(input: &[u8], produced: &[u8], dir: &tempfile::TempDir) {
    let path = write_archive(dir, "records.hlx", produced);
    let mut archive = Archive::open(&path).expect("open archive");
    archive.verify().expect("verify archive");
    let records: Vec<_> = archive.records().collect();
    assert!(!records.is_empty());
    for (ordinal, record) in records.iter().enumerate() {
        let expected_end = (record.source_offset + record.source_len) as usize;
        let expected = &input[record.source_offset as usize..expected_end];
        let by_ordinal = archive
            .read_record(Selector::Ordinal(ordinal as u64))
            .expect("ordinal record");
        assert_eq!(by_ordinal, expected);
        let by_name = archive
            .read_record(Selector::Name(&record.name))
            .expect("name record");
        assert_eq!(by_name, expected);
    }
}

#[test]
fn every_fasta_and_fastq_record_matches_reference_bytes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fasta = fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("vectors")
            .join("iupac.fa"),
    )
    .expect("read fasta");
    let mut fasta_archive = Vec::new();
    Archive::create(&fasta[..], &mut fasta_archive, Options::default()).expect("create fasta");
    assert_all_records_match_input(&fasta, &fasta_archive, &dir);

    let fastq = b"@r1\nACGTRYNacgt\n+\nIIIII#IIIII\n@r2\nACGT\n-\n!!!!\n@r3 wrapped\r\nACGT\r\nACGT\r\n+r3\r\nIIII\r\nIIII\r\n";
    let mut fastq_archive = Vec::new();
    Archive::create(&fastq[..], &mut fastq_archive, Options::default()).expect("create fastq");
    assert_all_records_match_input(fastq, &fastq_archive, &dir);
}

#[test]
fn record_extraction_reads_only_overlapping_blocks() {
    let record_one_len = BLOCK_TARGET - 3;
    let mut input = Vec::with_capacity(BLOCK_TARGET + 32);
    input.extend_from_slice(b">first\n");
    let mut line = [b'A'; 61];
    line[60] = b'\n';
    while input.len() + line.len() <= BLOCK_TARGET {
        input.extend_from_slice(&line);
    }
    assert_eq!(input.len(), record_one_len);
    input.extend_from_slice(b">second\nACGT\n");
    let mut produced = Vec::new();
    let summary = Archive::create(&input[..], &mut produced, Options::default()).expect("create");
    assert_eq!(summary.block_count, 2);
    assert_eq!(summary.record_count, 2);

    let footer_offset = produced.len() - FOOTER_LEN;
    let footer = decode_footer(&produced[footer_offset..]).expect("footer");
    let table_offset = footer.block_table_offset as usize;
    let first_entry = decode_block_entry(
        produced[table_offset..table_offset + BLOCK_ENTRY_LEN]
            .try_into()
            .expect("first entry bytes"),
    );
    let second_entry = decode_block_entry(
        produced[table_offset + BLOCK_ENTRY_LEN..table_offset + 2 * BLOCK_ENTRY_LEN]
            .try_into()
            .expect("second entry bytes"),
    );
    assert_eq!(first_entry.source_offset, 0);
    assert_eq!(first_entry.raw_len as usize, record_one_len);
    assert_eq!(second_entry.source_offset as usize, record_one_len);

    let dir = tempfile::tempdir().expect("tempdir");
    let first_data_end = HEADER_LEN + first_entry.stored_len as usize;
    let second_data_end = first_data_end + second_entry.stored_len as usize;

    let mut corrupt_first = produced.clone();
    corrupt_first[HEADER_LEN + first_entry.stored_len as usize / 2] ^= 0x01;
    let path = write_archive(&dir, "corrupt-first.hlx", &corrupt_first);
    let mut archive = Archive::open(&path).expect("open corrupt first");
    assert!(matches!(
        archive.verify(),
        Err(Error::CorruptBlock { block: 0, .. })
    ));
    let second = archive
        .read_record(Selector::Name(b"second"))
        .expect("second record");
    assert_eq!(second, b">second\nACGT\n");
    assert!(matches!(
        archive.read_record(Selector::Name(b"first")),
        Err(Error::CorruptBlock { block: 0, .. })
    ));

    let mut corrupt_second = produced.clone();
    corrupt_second[first_data_end + second_entry.stored_len as usize / 2] ^= 0x01;
    assert!(second_data_end <= corrupt_second.len());
    let path = write_archive(&dir, "corrupt-second.hlx", &corrupt_second);
    let mut archive = Archive::open(&path).expect("open corrupt second");
    assert!(matches!(
        archive.verify(),
        Err(Error::CorruptBlock { block: 1, .. })
    ));
    let first = archive
        .read_record(Selector::Name(b"first"))
        .expect("first record");
    assert_eq!(first.len(), record_one_len);
    assert_eq!(first, &input[..record_one_len]);
    assert!(matches!(
        archive.read_record(Selector::Name(b"second")),
        Err(Error::CorruptBlock { block: 1, .. })
    ));
}
