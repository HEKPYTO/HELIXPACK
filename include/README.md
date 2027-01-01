# include

[helixpack.h](helixpack.h) is the C header for the static library. It declares the opaque
`helixpack_archive` handle and functions for `helixpack_open`, `helixpack_list`,
`helixpack_extract`, and `helixpack_close`. Release archives ship this document as `C-ABI.md`.

`helixpack_open` opens and validates archive metadata and returns a handle through `out`. `path`
and `out` must be non-null. On success it returns `HELIXPACK_OK` and stores the handle in `*out`.

`helixpack_list` snapshots record metadata, including owned copies of each name, under the handle
mutex and releases the mutex before invoking callbacks. The callback receives a
`helixpack_record_view` and its `name` pointer. Both are valid only for the duration of that
callback; `name` is not NUL-terminated and must be copied to retain it. The callback returns 0 to
continue. Any nonzero return stops iteration and makes `helixpack_list` return
`HELIXPACK_ERR_CALLBACK`. Because iteration uses the snapshot, the callback may reenter
`helixpack_extract` or `helixpack_list` on the same handle, or close the handle with
`helixpack_close` without deadlock or use-after-free. The remaining callbacks still run from the
snapshot, but must not pass the closed handle to another API function.

`helixpack_list` and `helixpack_extract` serialize archive access with an internal mutex. A lock
poisoned by a caught panic makes the call return `HELIXPACK_ERR_CORRUPT`. Callers must not call
`helixpack_close` concurrently with another active call on the same handle from another thread,
except that a `helixpack_list` callback may close the handle as described above. Closing a handle
twice is undefined behavior.

`helixpack_extract` copies the selected zero-based ordinal record into a caller buffer. On entry it
sets `*written` to 0. `archive` and `written` must be non-null, and `out` may be null only when
`out_len` is 0. Calling it with a null buffer and zero length returns the required size with
`HELIXPACK_ERR_BUFFER_TOO_SMALL` for nonempty records and `HELIXPACK_OK` with size 0 for an empty
record. A buffer smaller than the record returns `HELIXPACK_ERR_BUFFER_TOO_SMALL` with the required
size in `*written`. `helixpack_close` releases the handle and accepts null.

Status values:

- `HELIXPACK_OK` (0): call succeeded.
- `HELIXPACK_ERR_INVALID_ARGUMENT` (1): a required pointer or callback is null, or the buffer
  arguments are inconsistent.
- `HELIXPACK_ERR_NOT_FOUND` (2): the requested record ordinal does not exist.
- `HELIXPACK_ERR_BUFFER_TOO_SMALL` (3): the output buffer is smaller than the required size.
- `HELIXPACK_ERR_IO` (4): filesystem I/O failed.
- `HELIXPACK_ERR_CORRUPT` (5): archive metadata, block, digest, or record index is invalid, a lock is
  poisoned, or a panic was caught at the FFI boundary.
- `HELIXPACK_ERR_UNSUPPORTED` (6): the archive version, content kind, or codec is unsupported.
- `HELIXPACK_ERR_CALLBACK` (7): the record callback returned nonzero.

Build and smoke test the library with `./scripts/check-c-abi.sh`. A panic inside the library is
caught at the FFI boundary and reported as `HELIXPACK_ERR_CORRUPT`.

## Supported platforms and limits

The C ABI is tested on every supported platform: Linux x86-64 glibc and Linux arm64 glibc. Other
targets are unsupported and not release-gated; macOS, Windows, and musl artifacts are not provided.
Calls are sequential per handle and serialize archive access with the handle mutex. `helixpack_open`
enforces the same 64 MiB archive metadata cap as the library, and `helixpack_extract` materializes
the selected record in memory. Allocation failures and malformed or oversized archives return status
codes instead of aborting or leaving partial output.

Formal modeling covers only pure FFI helper properties: mapping each error variant to a status code,
null-argument checks on modeled boolean inputs, output-buffer planning for bounded required lengths,
and mapping a nonzero callback result to `HELIXPACK_ERR_CALLBACK`. C ABI memory safety, raw pointer
validity, path strings, OS file contents, output buffer copies, handle lifetime and memory
management, mutex poisoning, unwind handling, callback iteration and record-view lifetime,
reentrancy, and foreign callback behavior are not formally modeled; they rely on tests, fuzzing, and
caller contracts. No encryption, code signing, notarization, or repair operation exists. No external
security audit is claimed.
