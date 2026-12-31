#ifndef HELIXPACK_H
#define HELIXPACK_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define HELIXPACK_OK 0
#define HELIXPACK_ERR_INVALID_ARGUMENT 1
#define HELIXPACK_ERR_NOT_FOUND 2
#define HELIXPACK_ERR_BUFFER_TOO_SMALL 3
#define HELIXPACK_ERR_IO 4
#define HELIXPACK_ERR_CORRUPT 5
#define HELIXPACK_ERR_UNSUPPORTED 6
#define HELIXPACK_ERR_CALLBACK 7

typedef struct helixpack_archive helixpack_archive;

typedef struct helixpack_record_view {
    uint64_t ordinal;
    uint64_t source_offset;
    uint64_t source_len;
    const uint8_t *name;
    size_t name_len;
} helixpack_record_view;

typedef int32_t (*helixpack_record_callback)(
    void *ctx,
    const helixpack_record_view *record
);

int32_t helixpack_open(const char *path, helixpack_archive **out);
int32_t helixpack_list(
    const helixpack_archive *archive,
    helixpack_record_callback callback,
    void *ctx
);
int32_t helixpack_extract(
    helixpack_archive *archive,
    uint64_t ordinal,
    uint8_t *out,
    size_t out_len,
    size_t *written
);
void helixpack_close(helixpack_archive *archive);

#ifdef __cplusplus
}
#endif

#endif
