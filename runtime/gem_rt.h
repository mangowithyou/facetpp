#ifndef GEM_RT_H
#define GEM_RT_H

#ifndef _POSIX_C_SOURCE
#  define _POSIX_C_SOURCE 200809L
#endif
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <math.h>
#include <time.h>

typedef struct {
    uint8_t* base;
    size_t cap;
    size_t used;
    uint32_t epoch;
} GemArena;

static inline GemArena gem_arena_create(size_t cap) {
    GemArena a;
    if (cap > SIZE_MAX - 15u) {
        a.base = NULL;
        a.cap = 0;
        a.used = 0;
        a.epoch = 0;
        return a;
    }
    size_t aligned = (cap + (size_t)15u) & ~(size_t)15u;
    size_t alloc_sz = aligned ? aligned : 16u;
    a.base = (uint8_t*)calloc(1, alloc_sz);
    a.cap = a.base ? alloc_sz : 0u;
    a.used = 0;
    a.epoch = 0;
    return a;
}

static inline void* gem_arena_alloc(GemArena* a, size_t bytes) {
    if (!a || !a->base || bytes > SIZE_MAX - 15u) return NULL;
    size_t need = (bytes + (size_t)15u) & ~(size_t)15u;
    if (a->used > a->cap || need > a->cap - a->used) return NULL;
    void* ptr = a->base + a->used;
    a->used += need;
    return ptr;
}

static inline void gem_arena_reset(GemArena* a) {
    if (a) { a->used = 0; a->epoch++; }
}

static inline void gem_arena_destroy(GemArena* a) {
    if (a && a->base) { free(a->base); a->base = NULL; a->cap = 0; a->used = 0; }
}

typedef struct {
    float *px, *py, *pz;
    float *vx, *vy, *vz;
    float *hx, *hy, *hz;
    uint32_t cap;
    uint32_t count;
} GemEcsSoA;

static inline GemEcsSoA gem_ecs_alloc(GemArena* a, uint32_t cap) {
    GemEcsSoA e;
    memset(&e, 0, sizeof(e));
#if UINT32_MAX > (SIZE_MAX / 4u)
    if ((size_t)cap > SIZE_MAX / sizeof(float)) return e;
#endif
    size_t fbytes = (size_t)cap * sizeof(float);
    e.px = (float*)gem_arena_alloc(a, fbytes);
    e.py = (float*)gem_arena_alloc(a, fbytes);
    e.pz = (float*)gem_arena_alloc(a, fbytes);
    e.vx = (float*)gem_arena_alloc(a, fbytes);
    e.vy = (float*)gem_arena_alloc(a, fbytes);
    e.vz = (float*)gem_arena_alloc(a, fbytes);
    e.hx = (float*)gem_arena_alloc(a, fbytes);
    e.hy = (float*)gem_arena_alloc(a, fbytes);
    e.hz = (float*)gem_arena_alloc(a, fbytes);
    e.cap = (e.px && e.py && e.pz && e.vx && e.vy && e.vz && e.hx && e.hy && e.hz) ? cap : 0u;
    e.count = 0u;
    return e;
}

static inline void gem_ecs_integrate(GemEcsSoA* e, float dt) {
    if (!e || !e->px || !e->py || !e->pz || !e->vx || !e->vy || !e->vz || e->count > e->cap) return;
    for (uint32_t i = 0; i < e->count; ++i) {
        e->px[i] += e->vx[i] * dt;
        e->py[i] += e->vy[i] * dt;
        e->pz[i] += e->vz[i] * dt;
    }
}

static inline void gem_ecs_wrap(GemEcsSoA* e, float bound) {
    if (!e || !e->px || !e->pz || e->count > e->cap) return;
    for (uint32_t i = 0; i < e->count; ++i) {
        if (e->px[i] > bound) e->px[i] = -bound;
        else if (e->px[i] < -bound) e->px[i] = bound;
        if (e->pz[i] > bound) e->pz[i] = -bound;
        else if (e->pz[i] < -bound) e->pz[i] = bound;
    }
}

static inline uint32_t gem_ecs_count_overlaps(const GemEcsSoA* e) {
    if (!e || !e->px || !e->py || !e->pz || !e->hx || !e->hy || !e->hz || e->count > e->cap) return 0u;
    uint32_t hits = 0;
    for (uint32_t i = 0; i < e->count; ++i) {
        for (uint32_t j = i + 1; j < e->count; ++j) {
            float ox = fminf(e->px[i] + e->hx[i], e->px[j] + e->hx[j]) - fmaxf(e->px[i] - e->hx[i], e->px[j] - e->hx[j]);
            float oy = fminf(e->py[i] + e->hy[i], e->py[j] + e->hy[j]) - fmaxf(e->py[i] - e->hy[i], e->py[j] - e->hy[j]);
            float oz = fminf(e->pz[i] + e->hz[i], e->pz[j] + e->hz[j]) - fmaxf(e->pz[i] - e->hz[i], e->pz[j] - e->hz[j]);
            if (ox > 0.0f && oy > 0.0f && oz > 0.0f) hits++;
        }
    }
    return hits;
}

static inline float gem_ray_aabb(
    float ox, float oy, float oz,
    float dx, float dy, float dz,
    float minx, float miny, float minz,
    float maxx, float maxy, float maxz
) {
    float o[3] = { ox, oy, oz }, d[3] = { dx, dy, dz };
    float mn[3] = { minx, miny, minz }, mx[3] = { maxx, maxy, maxz };
    float tmin = 0.0f, tmax = 1e30f;
    for (int k = 0; k < 3; ++k) {
        if (!isfinite(o[k]) || !isfinite(d[k]) || !isfinite(mn[k]) || !isfinite(mx[k])) return -1.0f;
        if (fabsf(d[k]) < 1e-6f) {
            if (o[k] < mn[k] || o[k] > mx[k]) return -1.0f;
        } else {
            float inv = 1.0f / d[k];
            float t1 = (mn[k] - o[k]) * inv;
            float t2 = (mx[k] - o[k]) * inv;
            if (t1 > t2) { float tmp = t1; t1 = t2; t2 = tmp; }
            if (t1 > tmin) tmin = t1;
            if (t2 < tmax) tmax = t2;
            if (tmin > tmax) return -1.0f;
        }
    }
    return tmin;
}

static inline float gem_bvh_raycast(
    const GemEcsSoA* e,
    float ox, float oy, float oz,
    float dx, float dy, float dz,
    float maxd
) {
    float best = -1.0f;
    if (!e || !e->px || !e->py || !e->pz || !e->hx || !e->hy || !e->hz || e->count > e->cap) return best;
    for (uint32_t i = 0; i < e->count; ++i) {
        float h = gem_ray_aabb(
            ox, oy, oz, dx, dy, dz,
            e->px[i] - e->hx[i], e->py[i] - e->hy[i], e->pz[i] - e->hz[i],
            e->px[i] + e->hx[i], e->py[i] + e->hy[i], e->pz[i] + e->hz[i]
        );
        if (h >= 0.0f && h <= maxd && (best < 0.0f || h < best)) best = h;
    }
    return best;
}

static inline double gem_now_ms(void) {
    struct timespec ts = {0, 0};
#if defined(CLOCK_MONOTONIC)
    clock_gettime(CLOCK_MONOTONIC, &ts);
#else
    timespec_get(&ts, TIME_UTC);
#endif
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec * 1e-6;
}

static inline long gem_rss_kb(void) {
#ifdef __linux__
    FILE* f = fopen("/proc/self/status", "r");
    if (!f) return -1;
    char line[256];
    long val = -1;
    while (fgets(line, sizeof(line), f)) {
        if (strncmp(line, "VmHWM:", 6) == 0) {
            val = strtol(line + 6, NULL, 10);
            break;
        }
    }
    fclose(f);
    return val;
#else
    return -1;
#endif
}

#endif
