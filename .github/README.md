# github configuration

- [workflows/ci.yml](workflows/ci.yml) runs the project checks: formatting, clippy with warnings as
  errors, tests, cargo-deny policy checks, dependency and license checks, the roundtrip corpus, and
  the determinism check.
- [workflows/fuzz.yml](workflows/fuzz.yml) runs the four fuzz targets nightly for 300 seconds each
  and supports manual dispatch.
- [dependabot.yml](dependabot.yml) keeps Cargo dependencies and GitHub Actions versions updated.
