#[cfg(unix)]
use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Output, Stdio};

use helixpack::archive::MAX_THREADS;
use helixpack::format::{BLOCK_TARGET, FOOTER_LEN, HEADER_LEN, decode_footer, metadata_crc32c};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_helixpack"))
}

fn vector_path(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("vectors")
        .join(name)
}

fn run(args: &[&str]) -> Output {
    bin().args(args).output().expect("run helixpack")
}

#[cfg(unix)]
fn run_os(args: &[OsString]) -> Output {
    bin().args(args).output().expect("run helixpack")
}

fn entry_count(path: &Path) -> usize {
    fs::read_dir(path)
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect::<Vec<_>>()
        .len()
}

#[cfg(unix)]
fn set_mode(path: &Path, value: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(value)).expect("set mode");
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).expect("metadata").permissions().mode() & 0o777
}

fn run_with_closed_stdout_pipe(args: &[&str]) -> Output {
    let mut child = bin()
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn helixpack");
    let mut stdout = child.stdout.take().expect("stdout");
    let mut first = [0u8; 1];
    stdout.read_exact(&mut first).expect("read first byte");
    drop(stdout);
    child.wait_with_output().expect("wait for helixpack")
}

#[test]
fn cli_roundtrip_test_and_info() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("in.fa");
    let archive = dir.path().join("in.hlx");
    let restored = dir.path().join("out.fa");
    fs::copy(vector_path("iupac.fa"), &input).expect("copy input");

    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(
        fs::read(&archive).expect("read archive"),
        fs::read(vector_path("iupac.fa.hlx")).expect("read golden")
    );

    let output = run(&["test", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("OK: 1 blocks, 4 records, 304 bytes"));

    let output = run(&["info", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("format: helixpack v1.0"));
    assert!(stdout.contains("content_kind: fasta"));
    assert!(stdout.contains("original_bytes: 304"));
    assert!(stdout.contains("records: 4"));

    let output = run(&["info", "--json", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid json output");
    assert_eq!(json["format"], "helixpack v1.0");
    assert_eq!(json["content_kind"], "fasta");
    assert_eq!(json["original_bytes"], 304);
    assert_eq!(json["archive_bytes"], 541);
    assert_eq!(json["blocks"], 1);
    assert_eq!(json["records"], 4);
    assert_eq!(json["digest"].as_str().map(str::len), Some(64));

    let output = run(&["list", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let listed = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        listed.lines().collect::<Vec<_>>(),
        vec![
            "0\tseq1\t0\t74",
            "1\tempty\t74\t14",
            "2\tseq3\t88\t61",
            "3\tseq4\t149\t155"
        ]
    );

    let output = run(&[
        "decompress",
        "-o",
        restored.to_str().expect("path"),
        archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(
        fs::read(&restored).expect("read restored"),
        fs::read(&input).expect("read input")
    );

    let output = run(&["compress", input.to_str().expect("path")]);
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        fs::read(vector_path("iupac.fa.hlx")).expect("read golden")
    );
}

#[test]
fn cli_multiblock_thread_counts_produce_identical_archives() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("multiblock.bin");
    let input_bytes: Vec<u8> = (0..=255u8).cycle().take(BLOCK_TARGET + 4096).collect();
    fs::write(&input, &input_bytes).expect("write input");
    let one = dir.path().join("one.hlx");
    let output = run(&[
        "compress",
        "-t",
        "1",
        "-o",
        one.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    let reference = fs::read(&one).expect("read reference");
    for (flag, threads) in [("--threads", "2"), ("-t", "4"), ("-t", "8")] {
        let archive = dir.path().join(format!("threads-{threads}.hlx"));
        let output = run(&[
            "compress",
            flag,
            threads,
            "-o",
            archive.to_str().expect("path"),
            input.to_str().expect("path"),
        ]);
        assert!(output.status.success());
        assert_eq!(fs::read(&archive).expect("read archive"), reference);
    }
    let output = run(&["test", one.to_str().expect("path")]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("OK: 2 blocks"));
}

#[test]
fn cli_thread_counts_produce_identical_archives() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = vector_path("iupac.fa");
    let one = dir.path().join("one.hlx");
    let four = dir.path().join("four.hlx");
    let eight = dir.path().join("eight.hlx");
    for (threads, path) in [("1", &one), ("4", &four), ("8", &eight)] {
        let output = run(&[
            "compress",
            "-t",
            threads,
            "-o",
            path.to_str().expect("path"),
            input.to_str().expect("path"),
        ]);
        assert!(output.status.success());
    }
    let one_bytes = fs::read(&one).expect("read one");
    assert_eq!(one_bytes, fs::read(&four).expect("read four"));
    assert_eq!(one_bytes, fs::read(&eight).expect("read eight"));
}

#[test]
fn cli_corrupt_input_fails_without_partial_output() {
    let dir = tempfile::tempdir().expect("tempdir");
    let corrupt = dir.path().join("corrupt.hlx");
    fs::copy(vector_path("iupac-flip-30.hlx"), &corrupt).expect("copy corrupt");
    let output_path = dir.path().join("out.fa");

    let output = run(&["test", corrupt.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(1));

    let output = run(&[
        "decompress",
        "-o",
        output_path.to_str().expect("path"),
        corrupt.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!output_path.exists());
    let entries: Vec<_> = fs::read_dir(dir.path())
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(entries.len(), 1);

    fs::write(&output_path, b"keep").expect("write existing output");
    #[cfg(unix)]
    set_mode(&output_path, 0o640);
    let output = run(&[
        "decompress",
        "-o",
        output_path.to_str().expect("path"),
        corrupt.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(&output_path).expect("read output"), b"keep");
    #[cfg(unix)]
    assert_eq!(mode(&output_path), 0o640);
    assert_eq!(entry_count(dir.path()), 2);
}

#[test]
fn cli_failed_decompress_preserves_existing_destination() {
    let dir = tempfile::tempdir().expect("tempdir");
    let output_path = dir.path().join("out.fa");
    let output_arg = output_path.to_str().expect("path");
    fs::write(&output_path, b"keep").expect("write existing output");
    #[cfg(unix)]
    set_mode(&output_path, 0o640);

    let truncated = vector_path("iupac-truncated.hlx");
    let output = run(&[
        "decompress",
        "-o",
        output_arg,
        truncated.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("truncated"));
    assert_eq!(fs::read(&output_path).expect("read output"), b"keep");
    #[cfg(unix)]
    assert_eq!(mode(&output_path), 0o640);
    assert_eq!(entry_count(dir.path()), 1);

    let mut mismatch = fs::read(vector_path("iupac.fa.hlx")).expect("read golden");
    let footer_offset = mismatch.len() - FOOTER_LEN;
    let footer = decode_footer(&mismatch[footer_offset..]).expect("footer");
    mismatch[footer_offset + 52] ^= 0x01;
    let table_start = footer.block_table_offset as usize;
    let index_start = footer.record_index_offset as usize;
    let crc = metadata_crc32c(
        &mismatch[..HEADER_LEN],
        &mismatch[table_start..index_start],
        &mismatch[index_start..footer_offset],
        &mismatch[footer_offset + 12..],
    );
    mismatch[footer_offset + 8..footer_offset + 12].copy_from_slice(&crc.to_le_bytes());
    let mismatch_path = dir.path().join("mismatch.hlx");
    fs::write(&mismatch_path, mismatch).expect("write mismatch archive");

    let output = run(&[
        "decompress",
        "-o",
        output_arg,
        mismatch_path.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("digest mismatch"));
    assert_eq!(fs::read(&output_path).expect("read output"), b"keep");
    #[cfg(unix)]
    assert_eq!(mode(&output_path), 0o640);
    assert_eq!(entry_count(dir.path()), 2);
}

#[test]
fn cli_fastq_roundtrip_info_and_list() {
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("mini.fq.hlx");
    let input = vector_path("mini.fq");
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(
        fs::read(&archive).expect("read archive"),
        fs::read(vector_path("mini.fq.hlx")).expect("read golden")
    );
    let output = run(&["info", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("content_kind: fastq"));
    assert!(stdout.contains("records: 4"));
    let output = run(&["list", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let listed = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        listed.lines().collect::<Vec<_>>(),
        vec![
            "0\tr1\t0\t78",
            "1\tr2\t78\t58",
            "2\tr4\t136\t14",
            "3\tr3\t150\t23"
        ]
    );
    let restored = dir.path().join("mini.fq.out");
    let output = run(&[
        "decompress",
        "-o",
        restored.to_str().expect("path"),
        archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(
        fs::read(&restored).expect("read restored"),
        fs::read(&input).expect("read input")
    );
}

#[test]
fn cli_extract_reads_records_by_name_and_ordinal() {
    let dir = tempfile::tempdir().expect("tempdir");
    let fasta_archive = vector_path("iupac.fa.hlx");
    let fasta_out = dir.path().join("record.fa");
    let output = run(&[
        "extract",
        "--record",
        "seq3",
        "-o",
        fasta_out.to_str().expect("path"),
        fasta_archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(
        fs::read(&fasta_out).expect("read record"),
        b">seq3 mixed endings\r\nACGTRYACGTACGTACGTACGT\r\nacgtryswkmbdhvn\n"
    );

    let output = run(&[
        "extract",
        "--ordinal",
        "1",
        "--stdout",
        fasta_archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, b">empty record\n");

    let fastq_input = fs::read(vector_path("mini.fq")).expect("read fastq");
    let fastq_archive = vector_path("mini.fq.hlx");
    let output = run(&[
        "extract",
        "--record",
        "r4",
        "--stdout",
        fastq_archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, b"@r4 empty\n\n+\n\n");
    let output = run(&[
        "extract",
        "--ordinal",
        "1",
        "--stdout",
        fastq_archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, &fastq_input[78..136]);

    let missing_out = dir.path().join("missing.out");
    let output = run(&[
        "extract",
        "--record",
        "missing",
        "-o",
        missing_out.to_str().expect("path"),
        fasta_archive.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!missing_out.exists());

    fs::write(&missing_out, b"keep").expect("write keep");
    let output = run(&[
        "extract",
        "--record",
        "missing",
        "-o",
        missing_out.to_str().expect("path"),
        fasta_archive.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(&missing_out).expect("read keep"), b"keep");
    assert_eq!(entry_count(dir.path()), 2);
}

#[cfg(unix)]
#[test]
fn cli_list_and_extract_preserve_raw_record_name_bytes() {
    use std::os::unix::ffi::OsStringExt;

    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("raw.fa");
    let archive = dir.path().join("raw.hlx");
    let record = b">seq\xff\nACGT\n";
    fs::write(&input, record).expect("write input");
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());

    let output = run(&["list", archive.to_str().expect("path")]);
    assert!(output.status.success());
    let mut expected = b"0\tseq\xff\t0\t".to_vec();
    expected.extend_from_slice(record.len().to_string().as_bytes());
    expected.push(b'\n');
    assert_eq!(output.stdout, expected);

    let archive_arg = archive.as_os_str().to_os_string();
    let raw_name = OsString::from_vec(b"seq\xff".to_vec());
    let output = run_os(&[
        OsString::from("extract"),
        OsString::from("--record"),
        raw_name.clone(),
        OsString::from("--stdout"),
        archive_arg.clone(),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, record);

    let output = run(&[
        "extract",
        "--ordinal",
        "0",
        "--stdout",
        archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, record);

    let output = run_os(&[
        OsString::from("extract"),
        OsString::from("--record"),
        raw_name.clone(),
        OsString::from("--ordinal"),
        OsString::from("0"),
        OsString::from("--stdout"),
        archive_arg.clone(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let output = run_os(&[
        OsString::from("extract"),
        OsString::from("--record"),
        raw_name,
        OsString::from("-o"),
        OsString::from("out"),
        OsString::from("--stdout"),
        archive_arg.clone(),
    ]);
    assert_eq!(output.status.code(), Some(2));

    let missing = dir.path().join("missing.out");
    let output = run_os(&[
        OsString::from("extract"),
        OsString::from("--record"),
        OsString::from_vec(b"seq\xfe".to_vec()),
        OsString::from("-o"),
        missing.as_os_str().to_os_string(),
        archive_arg,
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!missing.exists());
}

#[test]
fn cli_extract_duplicate_name_selects_first_record() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("dup.fa");
    let archive = dir.path().join("dup.hlx");
    let content = b">dup\nAA\n>dup\nCC\n";
    fs::write(&input, content).expect("write input");
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());

    let output = run(&["list", archive.to_str().expect("path")]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).expect("list output"),
        "0\tdup\t0\t8\n1\tdup\t8\t8\n"
    );

    let output = run(&[
        "extract",
        "--record",
        "dup",
        "--stdout",
        archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, b">dup\nAA\n");

    let output = run(&[
        "extract",
        "--ordinal",
        "1",
        "--stdout",
        archive.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(output.stdout, b">dup\nCC\n");
}

#[test]
fn cli_extract_rejects_invalid_arguments_and_corrupt_archives() {
    let fasta_archive = vector_path("iupac.fa.hlx");
    let archive = fasta_archive.to_str().expect("path");
    assert_eq!(run(&["extract", archive]).status.code(), Some(2));
    assert_eq!(
        run(&["extract", "--record", "seq1", archive]).status.code(),
        Some(2)
    );
    assert_eq!(
        run(&[
            "extract",
            "--record",
            "seq1",
            "--ordinal",
            "0",
            "--stdout",
            archive
        ])
        .status
        .code(),
        Some(2)
    );
    assert_eq!(
        run(&[
            "extract", "--record", "seq1", "-o", "out", "--stdout", archive
        ])
        .status
        .code(),
        Some(2)
    );

    let corrupt = vector_path("iupac-flip-30.hlx");
    let dir = tempfile::tempdir().expect("tempdir");
    let out_path = dir.path().join("record.out");
    let output = run(&[
        "extract",
        "--record",
        "seq1",
        "--stdout",
        corrupt.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let output = run(&[
        "extract",
        "--record",
        "seq1",
        "-o",
        out_path.to_str().expect("path"),
        corrupt.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(!out_path.exists());
}

#[test]
fn cli_corruption_sweep_fails_without_partial_output() {
    let golden = fs::read(vector_path("iupac.fa.hlx")).expect("read golden");
    let dir = tempfile::tempdir().expect("tempdir");
    let archive = dir.path().join("case.hlx");
    let decompressed_out = dir.path().join("decompressed.out");
    let extracted_out = dir.path().join("extracted.out");
    let archive_str = archive.to_str().expect("path");
    let decompressed_str = decompressed_out.to_str().expect("path");
    let extracted_str = extracted_out.to_str().expect("path");

    for offset in 0..golden.len() {
        let mut corrupted = golden.clone();
        corrupted[offset] ^= 0x01;
        fs::write(&archive, &corrupted).expect("write corrupt archive");
        let output = run(&["test", archive_str]);
        assert_eq!(output.status.code(), Some(1), "test flip {offset}");
        let output = run(&["decompress", "-o", decompressed_str, archive_str]);
        assert_eq!(output.status.code(), Some(1), "decompress flip {offset}");
        assert!(!decompressed_out.exists(), "partial decompress {offset}");
        let output = run(&[
            "extract",
            "--record",
            "seq1",
            "-o",
            extracted_str,
            archive_str,
        ]);
        assert_eq!(output.status.code(), Some(1), "extract flip {offset}");
        assert!(!extracted_out.exists(), "partial extract {offset}");
    }

    let footer_offset = golden.len() - FOOTER_LEN;
    let footer = decode_footer(&golden[footer_offset..]).expect("footer");
    let boundaries = [
        0,
        24,
        footer.block_table_offset as usize,
        footer.record_index_offset as usize,
        footer_offset,
        golden.len() - 1,
    ];
    for length in boundaries {
        fs::write(&archive, &golden[..length]).expect("write truncated archive");
        let output = run(&["test", archive_str]);
        assert_eq!(output.status.code(), Some(1), "test truncation {length}");
        let output = run(&["decompress", "-o", decompressed_str, archive_str]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "decompress truncation {length}"
        );
        assert!(!decompressed_out.exists());
        let output = run(&[
            "extract",
            "--record",
            "seq1",
            "-o",
            extracted_str,
            archive_str,
        ]);
        assert_eq!(output.status.code(), Some(1), "extract truncation {length}");
        assert!(!extracted_out.exists());
    }
}

#[test]
fn cli_list_handles_broken_pipe_without_panicking() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("large.fa");
    let archive = dir.path().join("large.hlx");
    let mut data = Vec::new();
    for index in 0..6000 {
        data.extend_from_slice(format!(">r{index}\nACGT\n").as_bytes());
    }
    fs::write(&input, data).expect("write input");
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    let mut child = bin()
        .args(["list", archive.to_str().expect("path")])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn list");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut line = String::new();
    reader.read_line(&mut line).expect("read first line");
    assert!(line.starts_with("0\tr0\t"));
    drop(reader);
    let output = child.wait_with_output().expect("wait for list");
    assert!(output.status.success());
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
}

#[test]
fn cli_compress_broken_pipe_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("large.bin");
    fs::write(&input, vec![b'x'; 2 * 1024 * 1024]).expect("write input");
    let output = run_with_closed_stdout_pipe(&["compress", input.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn cli_decompress_broken_pipe_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("large.bin");
    let archive = dir.path().join("large.hlx");
    fs::write(&input, vec![b'x'; 2 * 1024 * 1024]).expect("write input");
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    let output = run_with_closed_stdout_pipe(&["decompress", archive.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn cli_extract_stdout_broken_pipe_fails() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("large.fa");
    let archive = dir.path().join("large.hlx");
    let line = format!("{}\n", "A".repeat(80));
    fs::write(&input, format!(">big\n{}", line.repeat(20000))).expect("write input");
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    let output = run_with_closed_stdout_pipe(&[
        "extract",
        "--ordinal",
        "0",
        "--stdout",
        archive.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
}

#[cfg(unix)]
#[test]
fn cli_atomic_output_preserves_existing_permissions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = vector_path("iupac.fa");
    let archive = dir.path().join("out.hlx");
    fs::write(&archive, b"old").expect("write old output");
    set_mode(&archive, 0o600);
    let output = run(&[
        "compress",
        "-o",
        archive.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    assert_eq!(mode(&archive), 0o600);
    assert_eq!(
        fs::read(&archive).expect("read archive"),
        fs::read(vector_path("iupac.fa.hlx")).expect("read golden")
    );
    assert_eq!(entry_count(dir.path()), 1);
}

#[test]
fn cli_missing_input_preserves_existing_destination() {
    let dir = tempfile::tempdir().expect("tempdir");
    let output_path = dir.path().join("out.hlx");
    fs::write(&output_path, b"keep").expect("write existing output");
    #[cfg(unix)]
    set_mode(&output_path, 0o640);
    let missing = dir.path().join("missing.fa");
    let output = run(&[
        "compress",
        "-o",
        output_path.to_str().expect("path"),
        missing.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(&output_path).expect("read output"), b"keep");
    #[cfg(unix)]
    assert_eq!(mode(&output_path), 0o640);
    assert_eq!(entry_count(dir.path()), 1);
}

#[cfg(unix)]
#[test]
fn cli_output_to_dev_null_succeeds() {
    let input = vector_path("iupac.fa");
    let output = run(&["compress", "-o", "/dev/null", input.to_str().expect("path")]);
    assert!(output.status.success());
}

#[cfg(unix)]
#[test]
fn cli_output_rejects_directory() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = dir.path().join("in.fa");
    fs::copy(vector_path("iupac.fa"), &input).expect("copy input");
    let output_dir = dir.path().join("out");
    fs::create_dir(&output_dir).expect("create output dir");
    let output = run(&[
        "compress",
        "-o",
        output_dir.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output_dir.is_dir());
    let entries: Vec<_> = fs::read_dir(dir.path())
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(entries.len(), 2);
}

#[cfg(unix)]
#[test]
fn cli_output_replaces_symlink_atomically() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("tempdir");
    let input = vector_path("iupac.fa");
    let target = dir.path().join("target.hlx");
    let link = dir.path().join("link.hlx");
    fs::write(&target, b"old").expect("write target");
    symlink(&target, &link).expect("create symlink");
    let output = run(&[
        "compress",
        "-o",
        link.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert!(output.status.success());
    let link_meta = fs::symlink_metadata(&link).expect("link metadata");
    assert!(link_meta.file_type().is_file());
    assert!(!link_meta.file_type().is_symlink());
    assert_eq!(
        fs::read(&link).expect("read link"),
        fs::read(vector_path("iupac.fa.hlx")).expect("read golden")
    );
    assert_eq!(fs::read(&target).expect("read target"), b"old");
    assert_eq!(entry_count(dir.path()), 2);
}

#[cfg(unix)]
#[test]
fn cli_output_rejects_socket() {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::net::UnixListener;
    let dir = tempfile::tempdir().expect("tempdir");
    let input = vector_path("iupac.fa");
    let socket = dir.path().join("out.sock");
    let _listener = UnixListener::bind(&socket).expect("bind socket");
    let output = run(&[
        "compress",
        "-o",
        socket.to_str().expect("path"),
        input.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("I/O error"));
    assert!(
        fs::symlink_metadata(&socket)
            .expect("socket metadata")
            .file_type()
            .is_socket()
    );
    assert_eq!(entry_count(dir.path()), 1);
}

#[test]
fn cli_parse_args_rejects_invalid_thread_counts() {
    let zero = helixpack::cli::parse_args(["helixpack", "compress", "-t", "0", "input.fa"]);
    let zero = zero.expect_err("zero threads");
    assert!(
        zero.to_string()
            .contains(&format!("threads must be between 1 and {MAX_THREADS}"))
    );
    let too_many = (MAX_THREADS + 1).to_string();
    let high = helixpack::cli::parse_args([
        "helixpack",
        "compress",
        "--threads",
        too_many.as_str(),
        "input.fa",
    ]);
    let high = high.expect_err("too many threads");
    assert!(
        high.to_string()
            .contains(&format!("threads must be between 1 and {MAX_THREADS}"))
    );
    helixpack::cli::parse_args(["helixpack", "compress", "-t", "1", "input.fa"])
        .expect("valid thread count");
}

#[test]
fn cli_reports_usage_and_io_errors_with_expected_codes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing.fa");
    let output = run(&["compress", missing.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(1));

    let expected = format!("helixpack: threads must be between 1 and {MAX_THREADS}\n");
    let output = run(&["compress", "-t", "0", missing.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
    let too_many = (MAX_THREADS + 1).to_string();
    let output = run(&[
        "compress",
        "-t",
        too_many.as_str(),
        missing.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(String::from_utf8_lossy(&output.stderr), expected);
}
