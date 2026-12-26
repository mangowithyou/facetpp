#ifndef GEM_OS_OVERLAY_H
#define GEM_OS_OVERLAY_H

#include <stdint.h>

/* Permission bits matching spec `P <mask>` */
#define GEM_CAP_WINDOW       1u
#define GEM_CAP_OVERLAY      2u
#define GEM_CAP_INPUT_READ   4u
#define GEM_CAP_INPUT_INJECT 8u
#define GEM_CAP_IPC          16u
#define GEM_CAP_AUDIO        32u
#define GEM_CAP_NET          64u
#define GEM_CAP_FS_RO        128u
#define GEM_CAP_FS_RW        256u
#define GEM_CAP_GPU          512u

/* Overlay window flags matching spec `ow <w> <h> <flags>` */
#define GEM_OVL_TRANSPARENT   1u
#define GEM_OVL_CLICK_THROUGH 2u
#define GEM_OVL_TOPMOST       4u
#define GEM_OVL_BORDERLESS    8u
#define GEM_OVL_CURSOR        16u

typedef struct {
    uint32_t width;
    uint32_t height;
    uint32_t flags;
    uint32_t granted_caps;
} GemOverlayDesc;

/*
 * Platform overlay contracts (no browser/Chromium bundled):
 * - Windows: CreateWindowExW(WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_TOPMOST|WS_EX_TOOLWINDOW|WS_EX_NOACTIVATE)
 *            with UpdateLayeredWindow / DirectComposition + DXGI swapchain for alpha cursor surface.
 * - macOS:   AppKit NSPanel(borderless, nonactivatingPanel, floatingWindowLevel, ignoresMouseEvents=YES)
 *            backed by CAMetalLayer (opaque=NO) + CVDisplayLink.
 * - Linux:   Wayland wlr-layer-shell (ZWLR_LAYER_SHELL_V1_LAYER_OVERLAY, empty wl_region input mask)
 *            with X11 fallback (override_redirect=True, ARGB visual, XShapeCombineRectangles empty input).
 */
#if defined(_WIN32)
#  define GEM_OVERLAY_BACKEND "win32_layered"
#elif defined(__APPLE__)
#  define GEM_OVERLAY_BACKEND "appkit_nspanel"
#else
#  define GEM_OVERLAY_BACKEND "wayland_layer_shell_or_x11"
#endif

static inline int32_t gem_overlay_check_caps(const GemOverlayDesc* d) {
    if (!d) return -1;
    uint32_t need = GEM_CAP_WINDOW | ((d->flags & GEM_OVL_CURSOR) ? GEM_CAP_OVERLAY : 0u);
    return ((d->granted_caps & need) == need) ? 0 : -2;
}

#endif
