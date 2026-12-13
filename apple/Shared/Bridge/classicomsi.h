// The game library's C functions the Swift app calls (crates/omsi-app/src/apple_bridge.rs).

#ifndef CLASSICOMSI_H
#define CLASSICOMSI_H

#include <stddef.h>
#include <stdint.h>

/// A launcher command (`init`, `tick`, `lists`, `lines`, `map_overview`, `act`, `cli` ...) with
/// its JSON argument; the reply is JSON (`{"ok": true, "value": ...}` or `{"ok": false,
/// "error": "..."}`), freed with `classicomsi_bridge_free`.
char *classicomsi_bridge(const char *cmd, const char *json);
void classicomsi_bridge_free(char *reply);

/// The bus preview drawn by the game's renderer: 1 when a new picture (RGBA, `*out_w` x
/// `*out_h`) was written into `out`, 0 when the last one stands.
int32_t classicomsi_preview_frame(uint32_t w, uint32_t h, uint8_t *out, size_t cap, uint32_t *out_w, uint32_t *out_h);
void classicomsi_preview_orbit(float dx, float dy);
void classicomsi_preview_zoom(float k);
void classicomsi_preview_view(uint32_t view);

#endif
