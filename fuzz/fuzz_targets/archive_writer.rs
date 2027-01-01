#![no_main]

use helixpack::archive::{Archive, Options};
use helixpack::format::ContentKind;
use libfuzzer_sys::fuzz_target;

const MAX_INPUT: usize = 64 * 1024;

fuzz_target!(|data: &[u8]| {
    let content_kind = match data.first().copied().unwrap_or(0) % 4 {
        0 => None,
        1 => Some(ContentKind::Generic),
        2 => Some(ContentKind::Fasta),
        _ => Some(ContentKind::Fastq),
    };
    let threads = [1usize, 2, 4][usize::from(data.get(1).copied().unwrap_or(0) % 3)];
    let input = data.get(2..).unwrap_or(&[]);
    if input.len() > MAX_INPUT {
        return;
    }
    let options = Options {
        content_kind,
        threads,
    };
    let expected_kind = content_kind.unwrap_or(match input.first() {
        Some(b'>') => ContentKind::Fasta,
        Some(b'@') => ContentKind::Fastq,
        _ => ContentKind::Generic,
    });
    let mut single_output = Vec::new();
    let single_result = Archive::create(
        input,
        &mut single_output,
        Options {
            threads: 1,
            ..options
        },
    );
    let mut threaded_output = Vec::new();
    let threaded_result = Archive::create(input, &mut threaded_output, options);
    if let (Ok(single_summary), Ok(threaded_summary)) = (single_result, threaded_result) {
        assert_eq!(single_output, threaded_output);
        assert_eq!(single_summary, threaded_summary);
        let summary = single_summary;
        assert_eq!(summary.archive_len, single_output.len() as u64);
        assert_eq!(summary.original_len, input.len() as u64);
        assert_eq!(summary.content_kind, expected_kind);
        if input.is_empty() {
            assert_eq!(summary.block_count, 0);
            assert_eq!(summary.record_count, 0);
        } else {
            assert!(summary.block_count >= 1);
            assert!(summary.block_count <= summary.original_len);
            assert!(summary.record_count <= summary.original_len);
        }
        if expected_kind == ContentKind::Generic {
            assert_eq!(summary.record_count, 0);
        }
    }
});
