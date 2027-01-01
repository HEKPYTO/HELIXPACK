use std::fs;

use helixpack::archive::{Archive, Options, Summary};
use helixpack::format::{BLOCK_TARGET, ContentKind};

const GENERIC_HASH: &str = "bce003d8ba174b50e3e7dd98c1833894a9c04652b367d9ab7cb1ceee47aaf507";
const FASTA_HASH: &str = "8a1bf02dc64c96f41e1c35a865411d0d291cdd8fc8ab1a26a61a9850212b6fcd";
const FASTQ_HASH: &str = "4c945e0f58e41c8f7afa1d8ed5fa9de636ce4922503022e110c73f60542526d1";

const RECORDS: usize = 2_000;
const IUPAC: &[u8] = b"ACGTRYSWKMBDHVNacgtryswkmbdhvn";

fn deterministic_bytes(len: usize, seed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 64);
    let mut counter = 0u64;
    while out.len() < len {
        let mut hasher = blake3::Hasher::new();
        hasher.update(seed);
        hasher.update(&counter.to_le_bytes());
        out.extend_from_slice(hasher.finalize().as_bytes());
        counter += 1;
    }
    out.truncate(len);
    out
}

fn generic_input() -> Vec<u8> {
    let pattern = deterministic_bytes(64 * 1024, b"helixpack cross platform generic");
    let len = BLOCK_TARGET + 4097;
    pattern.iter().copied().cycle().take(len).collect()
}

fn record_eol(index: usize) -> &'static [u8] {
    if index % 3 == 1 { b"\r\n" } else { b"\n" }
}

fn record_len(index: usize) -> usize {
    4_300 + (index % 400)
}

fn generate_fasta() -> Vec<u8> {
    let mut out = Vec::new();
    let data = deterministic_bytes(RECORDS * 4_800, b"helixpack cross platform fasta");
    let mut cursor = 0usize;
    for index in 0..RECORDS {
        let eol = record_eol(index);
        out.extend_from_slice(format!(">seq{index} cross platform record {index}").as_bytes());
        out.extend_from_slice(eol);
        let seq_len = record_len(index);
        let width = 61 + (index % 17);
        let mut written = 0;
        while written < seq_len {
            let take = (seq_len - written).min(width);
            for _ in 0..take {
                let byte = data[cursor];
                cursor += 1;
                out.push(IUPAC[(byte as usize) % IUPAC.len()]);
            }
            out.extend_from_slice(eol);
            written += take;
        }
    }
    out
}

fn generate_fastq() -> Vec<u8> {
    let mut out = Vec::new();
    let data = deterministic_bytes(RECORDS * 4_800 * 2, b"helixpack cross platform fastq");
    let mut cursor = 0usize;
    for index in 0..RECORDS {
        let eol = record_eol(index);
        out.push(b'@');
        out.extend_from_slice(format!("seq{index} cross platform record {index}").as_bytes());
        out.extend_from_slice(eol);
        let seq_len = record_len(index);
        let width = 59 + (index % 23);
        let plus = if index % 2 == 0 {
            format!("+seq{index}")
        } else {
            "+".to_string()
        };
        let mut written = 0;
        while written < seq_len {
            let take = (seq_len - written).min(width);
            for _ in 0..take {
                let byte = data[cursor];
                cursor += 1;
                out.push(IUPAC[(byte as usize) % IUPAC.len()]);
            }
            out.extend_from_slice(eol);
            written += take;
        }
        out.extend_from_slice(plus.as_bytes());
        out.extend_from_slice(eol);
        let mut written = 0;
        while written < seq_len {
            let take = (seq_len - written).min(width);
            for _ in 0..take {
                let byte = data[cursor];
                cursor += 1;
                let quality = if index % 3 == 0 {
                    b"!#I"[(byte as usize) % 3]
                } else {
                    b'!' + (byte % 94)
                };
                out.push(quality);
            }
            out.extend_from_slice(eol);
            written += take;
        }
    }
    out
}

fn create_archive(input: &[u8], threads: usize) -> (Summary, Vec<u8>) {
    let options = Options {
        threads,
        ..Options::default()
    };
    let mut produced = Vec::new();
    let summary = Archive::create(input, &mut produced, options).expect("create archive");
    (summary, produced)
}

fn assert_threads_pinned(input: &[u8], kind: ContentKind, expected_hash: &str, label: &str) {
    let (single_summary, single) = create_archive(input, 1);
    let (threaded_summary, threaded) = create_archive(input, 4);
    assert_eq!(single_summary, threaded_summary, "{label} summaries");
    assert_eq!(single_summary.content_kind, kind, "{label} kind");
    assert!(
        single_summary.block_count > 1,
        "{label} spans multiple blocks"
    );
    assert_eq!(single, threaded, "{label} bytes across threads");
    assert_eq!(
        blake3::hash(&single).to_hex().as_str(),
        expected_hash,
        "{label} single-thread hash"
    );
    assert_eq!(
        blake3::hash(&threaded).to_hex().as_str(),
        expected_hash,
        "{label} four-thread hash"
    );
}

#[test]
fn generic_archive_matches_cross_platform_pin() {
    let input = generic_input();
    assert_eq!(input.len(), BLOCK_TARGET + 4097);
    let (summary, produced) = create_archive(&input, 1);
    assert_eq!(summary.content_kind, ContentKind::Generic);
    assert_eq!(summary.block_count, 2);
    assert_eq!(blake3::hash(&produced).to_hex().as_str(), GENERIC_HASH);

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("generic.hlx");
    fs::write(&path, &produced).expect("write archive");
    let mut archive = Archive::open(&path).expect("open archive");
    archive.verify().expect("verify archive");
    let mut restored = Vec::new();
    archive.decompress_to(&mut restored).expect("decompress");
    assert_eq!(restored, input);
}

#[test]
fn fasta_archive_matches_cross_platform_pin() {
    let input = generate_fasta();
    assert!(input.len() > BLOCK_TARGET);
    assert_threads_pinned(&input, ContentKind::Fasta, FASTA_HASH, "fasta");
}

#[test]
fn fastq_archive_matches_cross_platform_pin() {
    let input = generate_fastq();
    assert!(input.len() > BLOCK_TARGET);
    assert_threads_pinned(&input, ContentKind::Fastq, FASTQ_HASH, "fastq");
}
