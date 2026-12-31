# error

[mod.rs](mod.rs) defines the typed `Error` enum used across the library.

Variants separate I/O failures, truncation, invalid magic, unsupported versions, header and footer
errors, metadata checksum mismatch, layout errors, block corruption with block index, unsupported
codecs or content kinds, digest mismatch, record index mismatch, missing records, and usage errors.
`Error::exit_code` maps usage errors to 2 and every other error to 1.
