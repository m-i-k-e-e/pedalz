// Thin C wrapper over miniaudio: one full-duplex device (mono capture -> stereo playback)
// with a single callback, which is what a guitar effect wants.
#define MA_NO_DECODING
#define MA_NO_ENCODING
#define MA_NO_GENERATION
#define MA_NO_RESOURCE_MANAGER
#define MA_NO_NODE_GRAPH
#define MA_NO_ENGINE
#define MA_ENABLE_ONLY_SPECIFIC_BACKENDS
#define MA_ENABLE_PULSEAUDIO
#define MA_ENABLE_ALSA
#define MA_ENABLE_JACK
#define MA_ENABLE_NULL
#define MINIAUDIO_IMPLEMENTATION
#include "miniaudio.h"

#include <stdio.h>
#include <string.h>
#include <stdlib.h>

typedef void (*mt_process_fn)(void *user, const float *in, float *out, uint32_t frames);

typedef struct {
    uint32_t sample_rate;     // rate the callback runs at
    uint32_t period_frames;   // device period (at the device's own rate)
    uint32_t periods;
    uint32_t device_rate;
} mt_info;

typedef struct mt_audio {
    ma_context ctx;
    int ctx_ok;
    ma_device dev;
    int dev_ok;
    ma_device_info *play, *cap;
    ma_uint32 nplay, ncap;
    mt_process_fn fn;
    void *user;
    float *mono_out;
    uint32_t scratch;
} mt_audio;

#define SCRATCH_FRAMES 8192

static void data_cb(ma_device *d, void *out, const void *in, ma_uint32 frames) {
    mt_audio *a = (mt_audio *)d->pUserData;
    const float *src = (const float *)in;
    float *dst = (float *)out;
    while (frames > 0) {
        uint32_t n = frames < a->scratch ? frames : a->scratch;
        a->fn(a->user, src, a->mono_out, n);
        for (uint32_t i = 0; i < n; i++) { dst[2 * i] = a->mono_out[i]; dst[2 * i + 1] = a->mono_out[i]; }
        src += n; dst += 2 * (size_t)n; frames -= n;
    }
}

mt_audio *mt_audio_create(const char *backend) {
    mt_audio *a = (mt_audio *)calloc(1, sizeof *a);
    if (!a) return NULL;
    ma_backend list[1]; ma_uint32 n = 0;
    if (backend && *backend) {
        if (!strcmp(backend, "pulse")) list[n++] = ma_backend_pulseaudio;
        else if (!strcmp(backend, "alsa")) list[n++] = ma_backend_alsa;
        else if (!strcmp(backend, "jack")) list[n++] = ma_backend_jack;
        else if (!strcmp(backend, "null")) list[n++] = ma_backend_null;
    }
    ma_context_config cc = ma_context_config_init();
    cc.jack.pClientName = "pedalz";
    cc.pulse.pApplicationName = "Pedalz";
    if (ma_context_init(n ? list : NULL, n, &cc, &a->ctx) != MA_SUCCESS) { free(a); return NULL; }
    a->ctx_ok = 1;
    a->mono_out = (float *)calloc(SCRATCH_FRAMES, sizeof(float));
    a->scratch = SCRATCH_FRAMES;
    return a;
}

void mt_audio_stop(mt_audio *a) {
    if (a->dev_ok) { ma_device_uninit(&a->dev); a->dev_ok = 0; }
}

void mt_audio_destroy(mt_audio *a) {
    if (!a) return;
    mt_audio_stop(a);
    if (a->ctx_ok) ma_context_uninit(&a->ctx);
    free(a->mono_out);
    free(a);
}

const char *mt_audio_backend(mt_audio *a) { return ma_get_backend_name(a->ctx.backend); }

int mt_audio_refresh(mt_audio *a) {
    return ma_context_get_devices(&a->ctx, &a->play, &a->nplay, &a->cap, &a->ncap) == MA_SUCCESS ? 0 : -1;
}
int mt_audio_count(mt_audio *a, int is_capture) { return (int)(is_capture ? a->ncap : a->nplay); }
const char *mt_audio_name(mt_audio *a, int is_capture, int idx) {
    ma_device_info *l = is_capture ? a->cap : a->play;
    ma_uint32 n = is_capture ? a->ncap : a->nplay;
    return (idx >= 0 && (ma_uint32)idx < n) ? l[idx].name : "";
}

int mt_audio_start(mt_audio *a, int cap_idx, int play_idx, uint32_t rate, uint32_t period,
                   mt_process_fn fn, void *user, char *err, size_t errlen) {
    mt_audio_stop(a);
    a->fn = fn; a->user = user;
    ma_device_config c = ma_device_config_init(ma_device_type_duplex);
    c.sampleRate = rate;
    c.periodSizeInFrames = period;
    c.periods = 2;
    c.performanceProfile = ma_performance_profile_low_latency;
    c.noFixedSizedCallback = MA_TRUE;
    c.capture.format = ma_format_f32;  c.capture.channels = 1;
    c.playback.format = ma_format_f32; c.playback.channels = 2;
    if (cap_idx >= 0 && (ma_uint32)cap_idx < a->ncap) c.capture.pDeviceID = &a->cap[cap_idx].id;
    if (play_idx >= 0 && (ma_uint32)play_idx < a->nplay) c.playback.pDeviceID = &a->play[play_idx].id;
    c.dataCallback = data_cb;
    c.pUserData = a;
    c.pulse.pStreamNameCapture = "Pedalz input";
    c.pulse.pStreamNamePlayback = "Pedalz output";
    ma_result r = ma_device_init(&a->ctx, &c, &a->dev);
    if (r != MA_SUCCESS) { snprintf(err, errlen, "%s", ma_result_description(r)); return -1; }
    a->dev_ok = 1;
    r = ma_device_start(&a->dev);
    if (r != MA_SUCCESS) { snprintf(err, errlen, "%s", ma_result_description(r)); mt_audio_stop(a); return -1; }
    return 0;
}

void mt_audio_info(mt_audio *a, mt_info *o) {
    memset(o, 0, sizeof *o);
    if (!a->dev_ok) return;
    o->sample_rate = a->dev.sampleRate;
    o->period_frames = a->dev.playback.internalPeriodSizeInFrames;
    o->periods = a->dev.playback.internalPeriods;
    o->device_rate = a->dev.playback.internalSampleRate;
}
