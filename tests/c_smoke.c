#include "helixpack.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    uint64_t count;
    int matched_first;
    int matched_last;
} list_state;

typedef struct {
    uint64_t count;
    int extracted;
    helixpack_archive *archive;
    uint8_t *buffer;
    size_t buffer_len;
} reentrant_state;

typedef struct {
    uint64_t count;
    int post_close_name_ok;
    helixpack_archive *archive;
} close_state;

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

static int32_t on_fail(void *ctx, const helixpack_record_view *record) {
    uint64_t *calls = (uint64_t *)ctx;
    (void)record;
    (*calls)++;
    return 1;
}

static int32_t on_reentrant(void *ctx, const helixpack_record_view *record) {
    reentrant_state *state = (reentrant_state *)ctx;
    state->count++;
    if (record->ordinal == 1) {
        size_t written = 0;
        int32_t rc = helixpack_extract(state->archive, 1, state->buffer,
                                       state->buffer_len, &written);
        if (rc == HELIXPACK_OK && written == 14 &&
            memcmp(state->buffer, ">empty record\n", 14) == 0) {
            state->extracted = 1;
        }
    }
    return 0;
}

static int32_t on_close(void *ctx, const helixpack_record_view *record) {
    close_state *state = (close_state *)ctx;
    state->count++;
    if (record->ordinal == 2 && record->name_len == 4 &&
        memcmp(record->name, "seq3", 4) == 0) {
        state->post_close_name_ok = 1;
    }
    if (record->ordinal == 0) {
        helixpack_close(state->archive);
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "usage: c_smoke ARCHIVE\n");
        return 2;
    }
    helixpack_archive *invalid = NULL;
    int32_t rc = helixpack_open(NULL, &invalid);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT || invalid != NULL) {
        fprintf(stderr, "null path open check failed: rc=%d\n", (int)rc);
        return 1;
    }
    rc = helixpack_open(argv[1], NULL);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT) {
        fprintf(stderr, "null out open check failed: rc=%d\n", (int)rc);
        return 1;
    }
    helixpack_close(NULL);

    helixpack_archive *archive = NULL;
    rc = helixpack_open(argv[1], &archive);
    if (rc != HELIXPACK_OK || archive == NULL) {
        fprintf(stderr, "open failed: %d\n", (int)rc);
        return 1;
    }

    list_state state = {0, 0, 0};
    rc = helixpack_list(NULL, on_record, &state);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT) {
        fprintf(stderr, "null handle list check failed: rc=%d\n", (int)rc);
        helixpack_close(archive);
        return 1;
    }
    rc = helixpack_list(archive, NULL, &state);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT) {
        fprintf(stderr, "null callback list check failed: rc=%d\n", (int)rc);
        helixpack_close(archive);
        return 1;
    }
    rc = helixpack_list(archive, on_record, &state);
    if (rc != HELIXPACK_OK || state.count != 4 || !state.matched_first ||
        !state.matched_last) {
        fprintf(stderr, "list failed: rc=%d count=%llu\n", (int)rc,
                (unsigned long long)state.count);
        helixpack_close(archive);
        return 1;
    }

    uint64_t fail_calls = 0;
    rc = helixpack_list(archive, on_fail, &fail_calls);
    if (rc != HELIXPACK_ERR_CALLBACK || fail_calls != 1) {
        fprintf(stderr, "callback stop check failed: rc=%d calls=%llu\n",
                (int)rc, (unsigned long long)fail_calls);
        helixpack_close(archive);
        return 1;
    }

    size_t needed = 0;
    rc = helixpack_extract(NULL, 0, NULL, 0, &needed);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT) {
        fprintf(stderr, "null handle extract check failed: rc=%d\n", (int)rc);
        helixpack_close(archive);
        return 1;
    }
    rc = helixpack_extract(archive, 0, NULL, 0, NULL);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT) {
        fprintf(stderr, "null written extract check failed: rc=%d\n", (int)rc);
        helixpack_close(archive);
        return 1;
    }
    rc = helixpack_extract(archive, 0, NULL, 1, &needed);
    if (rc != HELIXPACK_ERR_INVALID_ARGUMENT) {
        fprintf(stderr, "null buffer extract check failed: rc=%d\n", (int)rc);
        helixpack_close(archive);
        return 1;
    }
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
    size_t missing_len = 0;
    rc = helixpack_extract(archive, 99, NULL, 0, &missing_len);
    if (rc != HELIXPACK_ERR_NOT_FOUND || missing_len != 0) {
        fprintf(stderr, "missing record check failed: rc=%d\n", (int)rc);
        free(buffer);
        helixpack_close(archive);
        return 1;
    }
    memset(buffer, 0, needed);
    reentrant_state reentrant = {0, 0, archive, buffer, needed};
    rc = helixpack_list(archive, on_reentrant, &reentrant);
    if (rc != HELIXPACK_OK || reentrant.count != 4 || !reentrant.extracted) {
        fprintf(stderr, "reentrant extract failed: rc=%d count=%llu\n",
                (int)rc, (unsigned long long)reentrant.count);
        free(buffer);
        helixpack_close(archive);
        return 1;
    }
    free(buffer);
    close_state close_test = {0, 0, archive};
    rc = helixpack_list(archive, on_close, &close_test);
    if (rc != HELIXPACK_OK || close_test.count != 4 ||
        !close_test.post_close_name_ok) {
        fprintf(stderr, "callback close failed: rc=%d count=%llu\n", (int)rc,
                (unsigned long long)close_test.count);
        if (close_test.count == 0) {
            helixpack_close(archive);
        }
        return 1;
    }
    printf("c-smoke: ok records=%llu\n", (unsigned long long)state.count);
    return 0;
}
