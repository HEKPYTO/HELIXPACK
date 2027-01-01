# Benchmarks

[baseline.json](baseline.json) is the committed benchmark baseline. It records host CPU and RAM,
thread counts, run count, GenZ repository and commit, gzip and zstd versions, input bytes and SHA-256,
exact commands, and results for helixpack, gzip -9, zstd -19, and GenZ with mandatory checksums.

Lower is better for archive bytes, compress ms, and decompress ms. Higher is better for ratio. Bold
marks the best value per metric, and losses remain in the tables.

## E. coli K-12 MG1655

Input: NC_000913.3 FASTA, 4,708,035 bytes, SHA-256
`6b195feda4c66140f6762742eb8b30c2652f02b45878b174f5b00ef85ecc95d7`.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---:|---:|---:|---:|
| helixpack | **1,160,678** | **4.0563** | 102 | 174 |
| gzip -9 | 1,387,088 | 3.3942 | 7,133 | 20 |
| zstd -19 | 1,315,192 | 3.5797 | 5,126 | 8 |
| GenZ checksum | 1,160,727 | 4.0561 | **10** | **6** |

HelixPack has the smallest archive and highest ratio on E. coli K-12 MG1655. GenZ checksum has the
lowest compression and decompression times.

## FASTQ DRR185769_1

Input: DRR185769_1 FASTQ, 22,841,338 bytes, SHA-256
`b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68`.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---:|---:|---:|---:|
| helixpack | 12,476,207 | 1.8308 | 373 | 842 |
| gzip -9 | 6,606,733 | 3.4573 | 12,837 | 119 |
| zstd -19 | **4,422,772** | **5.1645** | 23,398 | 96 |
| GenZ checksum | 7,276,402 | 3.1391 | **86** | **54** |

On DRR185769_1, helixpack produces a larger archive than gzip -9, zstd -19, and GenZ checksum. Its
compression is slower than GenZ checksum, and its decompression is slower than all three reference
tools.

## Whole-stream quality candidates

The concatenated raw quality stream on DRR185769_1 is 10,878,136 bytes. A whole-stream byte-RLE
quality estimate is 6,886,639 bytes. The codec resets runs at 8 MiB block boundaries. HelixPack selects
byte-RLE and still produces a larger archive than gzip -9, zstd -19, and GenZ checksum because its
quality encoding and record index overhead are larger.

## Method

Reference GenZ results use [ALSER-Lab/GenZ](https://github.com/ALSER-Lab/GenZ) at commit
`6247e3913b5ef039438caa7bf05ebfb1e073ac26` with `--checksum`. GenZ ran with four threads. The
helixpack, gzip -9, and zstd -19 runs used one thread. This release does not implement multithreaded
HelixPack compression.

Host: 13th Gen Intel(R) Core(TM) i9-13900K with 33,387,212,800 bytes RAM. Tool versions: gzip 1.14
and zstd 1.6.0. Values are the minimum of 5 runs. Exact commands are in
[baseline.json](baseline.json).

## Baseline checks

Regenerate the baseline with `./scripts/bench.sh`. The script builds the release binary, clones the
pinned GenZ commit, verifies every output byte for byte, writes `benches/baseline.json`, and prints
the comparison tables.

Run `./scripts/check-bench.sh` against the committed baseline. The script runs helixpack with `-t 1`.
It fails when helixpack archive size regresses by more than 5 percent against the committed baseline
for either dataset. For E. coli K-12 MG1655 it also fails when the archive exceeds GenZ or zstd size.
The FASTQ losses against GenZ and zstd are recorded without failing the check. Wall-clock timing
varies on shared hosts. Timing regression of more than 5 percent is enforced on the baseline CPU only
when `BENCH_STRICT_TIME=1`. The script always prints the measured timing ratio against baseline.
