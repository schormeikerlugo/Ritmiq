#pragma once
#include <MediaToolbox/MTAudioProcessingTap.h>
#include <stdbool.h>
#include <stdint.h>

typedef struct {
    uint64_t low, high;
    float beat;
    bool valid;
} RQSpectrum;

MTAudioProcessingTapRef _Nullable rq_create_tap(void) CF_RETURNS_RETAINED;
void rq_enable_tap(MTAudioProcessingTapRef _Nonnull tap, bool enabled);
void rq_set_sound(MTAudioProcessingTapRef _Nonnull tap, const float * _Nonnull gains, bool normalize);
RQSpectrum rq_spectrum(MTAudioProcessingTapRef _Nonnull tap, double seconds);
