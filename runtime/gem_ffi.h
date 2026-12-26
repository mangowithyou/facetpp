#ifndef GEM_FFI_H
#define GEM_FFI_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct GemHandle GemHandle;

typedef struct {
    uint32_t version;
    uint32_t caps_mask;
    uint32_t arena_budget_bytes;
    const char* ipc_endpoint;
} GemInitDesc;

typedef struct {
    float x;
    float y;
    float glow;
    uint32_t trail_len;
    uint32_t state;
    uint32_t click_pulse;
} GemCursorState;

/* Universal C-ABI entrypoints callable from C, C++, Rust, Python (ctypes), and JS/WASM */
int32_t gem_rt_version(void);
GemHandle* gem_rt_open_gemb(const uint8_t* bytes, size_t len, const GemInitDesc* desc);
int32_t gem_rt_step(GemHandle* h, uint32_t steps);
int32_t gem_rt_set_cursor(GemHandle* h, const GemCursorState* state);
int32_t gem_rt_emit_manifest(GemHandle* h, char* out_buf, size_t out_cap);
void gem_rt_close(GemHandle* h);

#ifdef __cplusplus
}
#endif

#endif
