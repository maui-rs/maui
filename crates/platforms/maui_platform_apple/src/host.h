#pragma once
#include <stdbool.h>
#include <stdint.h>

// Invoked by the platform view on its main thread. Dimensions are device pixels.
void maui_apple_frame(void *surface, int32_t width, int32_t height, float scale);
void maui_apple_activity(int32_t phase);
void maui_apple_touch(int32_t action, float x, float y);
void maui_apple_crown(float delta);
void maui_apple_press(int32_t key, bool down);

#include <stddef.h>
const uint8_t *maui_apple_exchange(const uint8_t *bytes, size_t count, size_t *length);
