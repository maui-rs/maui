/* Measures CPU-side commit cost only, with one existing text node. */
#include "maui.h"
#include <stdio.h>
#include <time.h>

int main(void) {
    const MauiWindow window = maui_window_create();
    struct {
        MauiBatch header;
        MauiCommand commands[2];
    } initial = {
        {{'M','A','U','I'}, 1, window, 1, 0, 2, 0},
        {{MAUI_CREATE, 0, 1, MAUI_TEXT, 0}, {MAUI_SET_ROOT, 0, 1, 0, 0}}
    };
    if (maui_submit((const uint8_t *)&initial, 72) != MAUI_OK) return 1;
    struct {
        MauiBatch header;
        MauiCommand command;
        uint8_t text[8];
    } edit = {
        {{'M','A','U','I'}, 1, window, 2, 1, 1, 8},
        {MAUI_SET_TEXT, 0, 1, 0, 8}, "00000000"
    };
    const int n = 1000000;
    const clock_t start = clock();
    for (int i = 0; i < n; i++) {
        edit.text[7] = (uint8_t)('0' + i % 10);
        if (maui_submit((const uint8_t *)&edit, sizeof(edit)) != MAUI_OK) return 2;
        edit.header.request++;
        edit.header.base_revision++;
    }
    const double elapsed = (double)(clock() - start) / CLOCKS_PER_SEC;
    uint64_t revision;
    if (maui_window_revision(window, &revision) != MAUI_OK || revision != (uint64_t)n + 1) return 3;
    printf("%d single-text commits, %.1f CPU ns/commit (no rendering)\n", n, elapsed * 1e9 / n);
    return maui_window_destroy(window);
}
