#include "helixpack.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    uint64_t count;
    int matched_first;
    int matched_last;
} list_state;

static int32_t on_record(void *ctx, const helixpack_record_view *record) {
    list_state *state = (list_state *)ctx;
    state->count++;
    if (record->ordinal == 0 && record->name_len == 4 &&
        memcmp(record->name, "seq1", 4) == 0 &&
        record->source_offset == 0 && record->source_len == 74) {
        state->matched_first = 1;
    }
    if (record->ordinal == 3 && record->name_len == 4 &&
        memcmp(record->name, "seq4", 4) == 0 &&
        record->source_offset == 149 && record->source_len == 155) {
        state->matched_last = 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: c_smoke ARCHIVE\n");
        return 2;
    }
    helixpack_archive *archive = NULL;
    int32_t rc = helixpack_open(argv[1], &archive);
    if (rc != HELIXPACK_OK || archive == NULL) {
        fprintf(stderr, "open failed: %d\n", (int)rc);
        return 1;
    }

    list_state state = {0, 0, 0};
    rc = helixpack_list(archive, on_record, &state);
    if (rc != HELIXPACK_OK || state.count != 4 || !state.matched_first ||
        !state.matched_last) {
        fprintf(stderr, "list failed: rc=%d count=%llu\n", (int)rc,
                (unsigned long long)state.count);
        helixpack_close(archive);
        return 1;
    }

    size_t needed = 0;
    rc = helixpack_extract(archive, 1, NULL, 0, &needed);
    if (rc != HELIXPACK_ERR_BUFFER_TOO_SMALL || needed != 14) {
        fprintf(stderr, "extract size failed: rc=%d needed=%zu\n", (int)rc,
                needed);
        helixpack_close(archive);
        return 1;
    }
    uint8_t *buffer = malloc(needed);
    if (buffer == NULL) {
        helixpack_close(archive);
        return 1;
    }
    size_t written = 0;
    rc = helixpack_extract(archive, 1, buffer, needed, &written);
    if (rc != HELIXPACK_OK || written != 14 ||
        memcmp(buffer, ">empty record\n", 14) != 0) {
        fprintf(stderr, "extract failed: rc=%d written=%zu\n", (int)rc,
                written);
        free(buffer);
        helixpack_close(archive);
        return 1;
    }
    uint8_t small[4];
    rc = helixpack_extract(archive, 1, small, sizeof small, &written);
    if (rc != HELIXPACK_ERR_BUFFER_TOO_SMALL || written != 14) {
        fprintf(stderr, "small buffer check failed: rc=%d written=%zu\n",
                (int)rc, written);
        free(buffer);
        helixpack_close(archive);
        return 1;
    }
    rc = helixpack_extract(archive, 99, NULL, 0, &needed);
    if (rc != HELIXPACK_ERR_NOT_FOUND) {
        fprintf(stderr, "missing record check failed: rc=%d\n", (int)rc);
        free(buffer);
        helixpack_close(archive);
        return 1;
    }
    free(buffer);
    helixpack_close(archive);
    printf("c-smoke: ok records=%llu\n", (unsigned long long)state.count);
    return 0;
}
