# include

[helixpack.h](helixpack.h) is the C header for the static library. It declares an opaque archive
handle and functions for `helixpack_open`, `helixpack_list`, `helixpack_extract`, and
`helixpack_close`.

`helixpack_open` opens and validates the archive metadata. `helixpack_list` calls a visitor with
each record view. The view name pointer is valid only for the duration of the callback, is not
NUL-terminated, and must be copied to retain it. The callback returns 0 to continue; any nonzero
return stops the iteration and makes `helixpack_list` return `HELIXPACK_ERR_CALLBACK`.

`helixpack_extract` copies the selected ordinal record into a caller buffer. On entry it sets
`*written` to 0. Calling it with a null buffer and zero length returns the required size with
`HELIXPACK_ERR_BUFFER_TOO_SMALL` for nonempty records and `HELIXPACK_OK` with size 0 for an empty
record. A buffer smaller than the record also returns `HELIXPACK_ERR_BUFFER_TOO_SMALL` with the
required size in `*written`. `helixpack_close` releases the handle.

Build and smoke test the library with `./scripts/check-c-abi.sh`. Status values are
`HELIXPACK_OK` plus invalid argument, not found, buffer too small, I/O error, corrupt archive,
unsupported feature, and callback failure. A panic inside the library is caught at the FFI boundary
and reported as `HELIXPACK_ERR_CORRUPT`.
