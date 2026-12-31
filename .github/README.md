# github configuration

- [workflows/ci.yml](workflows/ci.yml) runs the project checks: formatting, clippy with warnings as
  errors, tests, cargo-deny policy checks, dependency and license checks, the roundtrip corpus, the
  determinism check, and the C ABI smoke test.
- [workflows/fuzz.yml](workflows/fuzz.yml) runs the four fuzz targets nightly for 300 seconds each
  and supports manual dispatch.
- [workflows/release-build.yml](workflows/release-build.yml) runs dependency checks, generates an
  SPDX SBOM, tests each target, builds Linux x86-64 and macOS arm64 archives with the binary,
  static library, header, man page, completions, and SBOM, emits SHA-256 checksums, and uploads them
  as workflow artifacts on tag or dispatch without publishing a release.
- [dependabot.yml](dependabot.yml) keeps Cargo dependencies and GitHub Actions versions updated.
