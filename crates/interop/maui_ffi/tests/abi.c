#include "maui.h"
#include <assert.h>
#include <string.h>

_Static_assert(sizeof(MauiBatch) == 40, "batch layout");
_Static_assert(sizeof(MauiCommand) == 16, "command layout");
_Static_assert(sizeof(MauiEvent) == 40, "event layout");

int main(void) {
    MauiWindow window = maui_window_create();
    assert(window != 0);
    struct {
        MauiBatch header;
        MauiCommand commands[4];
        uint8_t text[4];
    } packet = {
        {{'M','A','U','I'}, 1, window, 5, 0, 4, 4},
        {{MAUI_CREATE, 0, 1, MAUI_BUTTON, 0},
         {MAUI_SET_ROOT, 0, 1, 0, 0},
         {MAUI_SET_TEXT, 0, 1, 0, 4},
         {MAUI_BIND, 0, 1, MAUI_ACTIVATE, 9}},
        {'M','A','U','I'}
    };
    const size_t len = sizeof(MauiBatch) + 4 * sizeof(MauiCommand) + 4;
    assert(maui_submit((const uint8_t *)&packet, len) == MAUI_OK);
    assert(maui_submit((const uint8_t *)&packet, len) == MAUI_REVISION_CONFLICT);
    memset(&packet, 0, sizeof(packet));
    uint8_t text[4];
    size_t size = 0;
    assert(maui_read_text(window, 1, text, sizeof(text), &size) == MAUI_OK);
    assert(size == 4 && memcmp(text, "MAUI", 4) == 0);
    assert(maui_activate(window, 1) == MAUI_OK);
    MauiEvent event;
    assert(maui_poll_event(window, &event) == MAUI_OK);
    assert(event.binding == 9 && event.node == 1 && event.revision == 1);
    assert(event.window == window && event.request == 5 && event.kind == MAUI_ACTIVATE);
    assert(maui_window_destroy(window) == MAUI_OK);
    assert(maui_activate(window, 1) == MAUI_INVALID_WINDOW);
    return 0;
}
