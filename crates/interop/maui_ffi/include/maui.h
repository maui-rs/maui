#ifndef MAUI_H
#define MAUI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef int32_t MauiStatus;
typedef uint64_t MauiWindow;
enum {
    MAUI_OK = 0,
    MAUI_INVALID_BATCH = 1,
    MAUI_VERSION_MISMATCH = 2,
    MAUI_INVALID_WINDOW = 3,
    MAUI_REVISION_CONFLICT = 4,
    MAUI_INVALID_NODE = 5,
    MAUI_INVALID_TREE = 6,
    MAUI_WRONG_KIND = 7,
    MAUI_UNBOUND = 8,
    MAUI_LIMIT = 9,
    MAUI_INVALID_ARGUMENT = 10,
    MAUI_NO_EVENT = 11,
    MAUI_QUEUE_FULL = 12,
    MAUI_CLOSED = 13,
    MAUI_BUFFER_TOO_SMALL = 14,
    MAUI_UNSUPPORTED = 15,
    MAUI_BUSY = 16,
    MAUI_INTERNAL_ERROR = 17
};

enum { MAUI_COLUMN = 1, MAUI_TEXT = 2, MAUI_BUTTON = 3 };
enum {
    MAUI_CREATE = 1, MAUI_REMOVE_SUBTREE = 2, MAUI_APPEND_CHILD = 3,
    MAUI_SET_ROOT = 5, MAUI_SET_WIDTH = 10, MAUI_SET_HEIGHT = 11,
    MAUI_SET_BACKGROUND = 12, MAUI_SET_TEXT = 20,
    MAUI_BIND = 30, MAUI_UNBIND = 31
};
enum { MAUI_ACTIVATE = 1, MAUI_READY = 2, MAUI_OVERFLOW = 3 };

/* Wire format is little-endian, including float bit patterns. Concatenate one
   header, count commands, then UTF-8 bytes. Native structs fit on LE hosts. */
typedef struct {
    uint8_t magic[4];  /* {'M','A','U','I'} */
    uint32_t version;  /* 1 */
    uint64_t window, request, base_revision;
    uint32_t count, data_len;
} MauiBatch;
typedef struct {
    uint16_t opcode, flags; /* flags = 0 */
    uint32_t node, a, b;
} MauiCommand;

/* Host-native, caller-owned output. No borrowed pointers. */
typedef struct {
    uint64_t window, revision, request;
    uint32_t kind, node, binding, reserved;
} MauiEvent;

/* All input bytes must remain readable and immutable during each call.
   Outputs must be aligned, writable and disjoint. No pointers are retained. */
MauiStatus maui_validate_batch(const uint8_t *bytes, size_t len);
MauiWindow maui_window_create(void); /* initially empty, revision 0; 0 on failure */
MauiStatus maui_window_destroy(MauiWindow window);
MauiStatus maui_submit(const uint8_t *bytes, size_t len);
MauiStatus maui_window_revision(MauiWindow window, uint64_t *revision);
/* UTF-8 without a terminator. Pass NULL and 0 to query required length. */
MauiStatus maui_read_text(MauiWindow window, uint32_t node, uint8_t *out,
                          size_t capacity, size_t *length);
MauiStatus maui_activate(MauiWindow window, uint32_t node);
MauiStatus maui_poll_event(MauiWindow window, MauiEvent *event);
/* Foreign worker threads only. Destroying the window wakes pending waits. */
MauiStatus maui_wait_event(MauiWindow window, MauiEvent *event);
/* Native desktop, iOS, tvOS or watchOS application entry point. Call once on the main thread. */
MauiStatus maui_window_run(MauiWindow window);

#ifdef __cplusplus
}
#endif
#endif
