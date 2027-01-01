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
| helixpack | **1,160,678** | **4.0563** | 104 | 208 |
| gzip -9 | 1,387,088 | 3.3942 | 7,201 | 16 |
| zstd -19 | 1,315,192 | 3.5797 | 4,177 | 7 |
| GenZ checksum | 1,160,727 | 4.0561 | **8** | **4** |

HelixPack has the smallest archive and highest ratio on E. coli K-12 MG1655. GenZ checksum has the
lowest compression and decompression times.

## FASTQ DRR185769_1

Input: DRR185769_1 FASTQ, 22,841,338 bytes, SHA-256
`b21954d67bfbbb62219472adef534e28db76a79f47625909f3c05bfa8df09b68`.

| Tool | Archive bytes | Ratio | Compress ms | Decompress ms |
|---|---:|---:|---:|---:|
| helixpack | 12,476,207 | 1.8308 | 366 | 813 |
| gzip -9 | 6,606,733 | 3.4573 | 7,309 | 96 |
| zstd -19 | **4,422,772** | **5.1645** | 21,726 | **27** |
| GenZ checksum | 7,276,402 | 3.1391 | **37** | 35 |

On DRR185769_1, helixpack produces a larger archive than gzip -9, zstd -19, and GenZ checksum. Its
compression is slower than GenZ checksum, and its decompression is slower than all three reference
tools.

## HelixPack thread scaling

HelixPack compresses blocks concurrently when given more than one thread and writes blocks in input
order. Archive bytes are identical for every thread count. Decompression is single-threaded.

### E. coli K-12 MG1655

| Threads | Archive bytes | Ratio | Compress ms | Decompress ms |
|---:|---:|---:|---:|---:|
| 1 | **1,160,678** | **4.0563** | **104** | **208** |
| 4 | **1,160,678** | **4.0563** | 117 | 212 |

E. coli K-12 MG1655 fits in one 8 MiB block, so compression has no second block to process
concurrently and thread scaling cannot help. The four-thread run is slightly slower because there
is no parallel work to offset thread coordination.

### DRR185769_1

| Threads | Archive bytes | Ratio | Compress ms | Decompress ms |
|---:|---:|---:|---:|---:|
| 1 | **12,476,207** | **1.8308** | 366 | 813 |
| 4 | **12,476,207** | **1.8308** | **154** | **519** |

DRR185769_1 splits into 3 blocks at record boundaries. Four threads reduce compression from 366 ms
to 154 ms, a 2.38x speedup; the fourth thread has no block to process. The speedup depends on the
number of blocks, not only the thread count. Decompression uses one thread, so its measured
difference is timing variance on the shared host, not a thread scaling effect.

## Whole-stream quality candidates

The concatenated raw quality stream on DRR185769_1 is 10,878,136 bytes. A whole-stream byte-RLE
quality estimate is 6,886,639 bytes. The codec resets runs at 8 MiB block boundaries. HelixPack selects
byte-RLE and still produces a larger archive than gzip -9, zstd -19, and GenZ checksum because its
quality encoding and record index overhead are larger.

## Method

Reference GenZ results use [ALSER-Lab/GenZ](https://github.com/ALSER-Lab/GenZ) at commit
`6247e3913b5ef039438caa7bf05ebfb1e073ac26` with `--checksum` and four threads. The helixpack, gzip -9,
and zstd -19 compressors use the thread counts shown; gzip -9 and zstd -19 are single-threaded.
HelixPack compression ran with `-t 1` and `-t 4`; decompression is single-threaded. The single-thread
and four-thread HelixPack archives are byte-identical for both datasets.

Host: 13th Gen Intel(R) Core(TM) i9-13900K with 33,387,212,800 bytes RAM. Tool versions: gzip 1.14
and zstd 1.6.0. Values are the minimum of 5 runs. Input checksums use SHA-256. Timing uses wall-clock
milliseconds from Bash `EPOCHREALTIME` when available, Perl `Time::HiRes` as a fallback, then `date`.
CPU and RAM detection read `/proc/cpuinfo` and `/proc/meminfo` on Linux and `sysctl` on macOS.
SHA-256 uses `sha256sum` or `shasum -a 256`. Wall-clock timings vary on shared hosts and hybrid CPUs
with performance and efficiency cores, especially for single-threaded work. Exact commands are in
[baseline.json](baseline.json).

## Baseline checks

Regenerate the baseline with `./scripts/bench.sh`. The script builds the release binary, clones the
pinned GenZ commit, verifies every output byte for byte including byte-identical single and multi
thread HelixPack archives, writes `benches/baseline.json` with `helixpack_threads`,
`helixpack_multi_threads`, per-dataset `helixpack` and `helixpack_multi` results and commands, and
prints the comparison and thread scaling tables. `BENCH_HELIX_MULTI_THREADS` overrides the
multi-thread count (default 4).

Run `./scripts/check-bench.sh` against the committed baseline. The script validates the
`helixpack_multi_threads` field, the per-dataset `helixpack_multi` result fields, and the
`helixpack_compress_multi` command, and fails clearly when any are missing. It runs helixpack with
`-t 1` and with the baseline multi-thread count, verifies the archives are byte-identical, checks
roundtrip decompression, and fails when either archive size regresses by more than 5 percent against
the committed baseline. For E. coli K-12 MG1655 it also fails when the archive exceeds GenZ or zstd
size. The FASTQ losses against GenZ and zstd are recorded without failing the check. The script prints
measured compress and decompress times for both thread settings. Wall-clock timing varies on shared
hosts. Timing regression of more than 5 percent is enforced on the baseline CPU only when
`BENCH_STRICT_TIME=1`; enforcement covers both the single-thread and multi-thread HelixPack timings.
CPU detection reads `/proc/cpuinfo` on Linux and `sysctl` on macOS, and CI runs the script on the
Linux x86-64 runner.
