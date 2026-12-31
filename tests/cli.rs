use std::fs;
use std::path::Path;
use std::process::{Command, Output};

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
    let output = run(&[
        "decompress",
        "-o",
        output_path.to_str().expect("path"),
        corrupt.to_str().expect("path"),
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(fs::read(&output_path).expect("read output"), b"keep");
    let entries: Vec<_> = fs::read_dir(dir.path())
        .expect("read dir")
        .map(|entry| entry.expect("entry").file_name())
        .collect();
    assert_eq!(entries.len(), 2);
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
fn cli_reports_usage_and_io_errors_with_expected_codes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing.fa");
    let output = run(&["compress", missing.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(1));

    let output = run(&["compress", "-t", "0", missing.to_str().expect("path")]);
    assert_eq!(output.status.code(), Some(2));
}
