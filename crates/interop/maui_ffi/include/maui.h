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

enum { MAUI_COLUMN = 1, MAUI_TEXT = 2, MAUI_BUTTON = 3, MAUI_ROW = 4,
       MAUI_SCROLL = 5, MAUI_IMAGE = 6, MAUI_INPUT = 7, MAUI_LIST = 8 };
enum {
    MAUI_CREATE = 1, MAUI_REMOVE_SUBTREE = 2, MAUI_APPEND_CHILD = 3,
    MAUI_SET_ROOT = 5, MAUI_SET_WIDTH = 10, MAUI_SET_HEIGHT = 11,
    MAUI_SET_BACKGROUND = 12, MAUI_SET_TEXT = 20,
    MAUI_BIND = 30, MAUI_UNBIND = 31
};
enum { MAUI_ACTIVATE = 1, MAUI_READY = 2, MAUI_OVERFLOW = 3, MAUI_CHANGE = 4,
       MAUI_FOCUS = 5, MAUI_KEY_DOWN = 6, MAUI_KEY_UP = 7, MAUI_PINCH = 8,
       MAUI_CAPABILITIES_CHANGED = 9 };
enum { MAUI_SHIFT = 1, MAUI_CONTROL = 2, MAUI_ALT = 4, MAUI_PLATFORM = 8, MAUI_FUNCTION = 16 };

enum {
    MAUI_CAP_TEXT_INPUT = 1u << 0,
    MAUI_CAP_SOFT_KEYBOARD = 1u << 1,
    MAUI_CAP_CLIPBOARD = 1u << 2,
    MAUI_CAP_INSETS = 1u << 3,
    MAUI_CAP_ACCESSIBILITY = 1u << 4,
    MAUI_CAP_SYSTEM_BACK = 1u << 5,
    MAUI_CAP_BACK_INTERCEPTION = 1u << 6,
    MAUI_CAP_APP_LIFECYCLE = 1u << 7,
    MAUI_CAP_MEMORY_WARNING = 1u << 8,
    MAUI_CAP_OPEN_URLS = 1u << 9,
    MAUI_CAP_SYSTEM_THEME = 1u << 10,
    MAUI_CAP_KEYBOARD = 1u << 11,
    MAUI_CAP_MULTI_WINDOW = 1u << 12,
    MAUI_CAP_NATIVE_VIEW = 1u << 13,
    MAUI_CAP_RESIZE = 1u << 14,
    MAUI_CAP_TEXT_SCALE = 1u << 15,
    MAUI_CAP_TEXT_ENTRY = 1u << 16,
    MAUI_CAP_DIRECTIONAL_FOCUS = 1u << 17,
    MAUI_CAP_LAUNCH_URLS = 1u << 18,
    MAUI_CAP_REOPEN = 1u << 19,
    MAUI_CAP_CURSOR = 1u << 20,
    MAUI_CAP_MINIMIZE = 1u << 21,
    MAUI_CAP_MAXIMIZE = 1u << 22,
    MAUI_CAP_FULLSCREEN = 1u << 23,
    MAUI_CAP_HIGH_CONTRAST = 1u << 24,
    MAUI_CAP_REDUCE_MOTION = 1u << 25,
    MAUI_CAP_LOCALE = 1u << 26,
    MAUI_CAP_LAYOUT_DIRECTION = 1u << 27,
    MAUI_CAP_INPUT_REGION = 1u << 28,
    MAUI_CAP_SYSTEM_BAR_APPEARANCE = 1u << 29
};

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
typedef struct { uint32_t mounted, supported, pending, inactive; } MauiCapabilityState;
/* phase is 0/1 for blur/focus or initial/repeated key down.
   Pinch phases are 0 start, 1 move, 2 end and 3 cancel.
   key contains key_len UTF-8 bytes, truncated at a scalar boundary. */
typedef struct {
    MauiEvent event;
    uint32_t phase, modifiers;
    float x, y, delta;
    uint32_t key_len;
    uint8_t key[32];
} MauiDetailedEvent;

/* All input bytes must remain readable and immutable during each call.
   Outputs must be aligned, writable and disjoint. No pointers are retained. */
MauiStatus maui_validate_batch(const uint8_t *bytes, size_t len);
MauiWindow maui_window_create(void); /* initially empty, revision 0; 0 on failure */
MauiStatus maui_window_destroy(MauiWindow window);
MauiStatus maui_submit(const uint8_t *bytes, size_t len);
MauiStatus maui_window_revision(MauiWindow window, uint64_t *revision);
MauiStatus maui_window_capabilities(MauiWindow window, uint32_t *bits);
MauiStatus maui_window_capability_state(MauiWindow window, MauiCapabilityState *state);
/* Consumes one event from the same queue. wait=0 polls, wait=1 waits on worker threads. */
MauiStatus maui_next_event(MauiWindow window, uint32_t wait, MauiDetailedEvent *out);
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
