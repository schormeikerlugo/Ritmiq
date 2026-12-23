#include "../Bridge/Spectrum.h"
#include <Accelerate/Accelerate.h>
#include <stdatomic.h>
#include <math.h>

// AVPlayer may decode ahead of the audible position. Keep only timestamped
// display levels, never PCM history. Audio writes; UI reads without waiting.
#define logN 10
#define N (1 << logN)
enum { capacity = 128 };
typedef struct {
    _Atomic uint64_t stamp, low, high;
    _Atomic float beat;
} Slot;

typedef struct {
    _Atomic bool enabled;
    _Atomic unsigned cursor;
    Slot slots[capacity];
    FFTSetup fft;
    double rate;
    int filled;
    float window[N], pcm[N], real[N/2], imag[N/2], power[N/2];
    float bassMean, envelope, bands[16];
} Meter;

static void initialize(MTAudioProcessingTapRef tap, void *client, void **storage) {
    *storage = client;
}

static void finish(MTAudioProcessingTapRef tap) {
    Meter *m = MTAudioProcessingTapGetStorage(tap);
    vDSP_destroy_fftsetup(m->fft);
    free(m);
}

static void prepare(MTAudioProcessingTapRef tap, CMItemCount maxFrames, const AudioStreamBasicDescription *format) {
    Meter *m = MTAudioProcessingTapGetStorage(tap);
    m->rate = format->mFormatID == kAudioFormatLinearPCM && (format->mFormatFlags & kAudioFormatFlagIsFloat)
        && format->mBitsPerChannel == 32 ? format->mSampleRate : 0;
    m->filled = 0;
}

static void analyze(Meter *m, double center) {
    vDSP_vmul(m->pcm, 1, m->window, 1, m->pcm, 1, N);
    DSPSplitComplex split = { m->real, m->imag };
    vDSP_ctoz((DSPComplex *)m->pcm, 2, &split, 1, N/2);
    vDSP_fft_zrip(m->fft, &split, 1, logN, FFT_FORWARD);
    vDSP_zvmags(&split, 1, m->power, 1, N/2);
    // Skip DC/Nyquist. The first bands cover bass; the rest follow the
    // logarithmic spacing of musical frequencies. Normalize for sample rate.
    static const float edges[] = { 60, 90, 130, 180, 240, 320, 440, 640, 900, 1250, 1800, 2600, 3900, 5800, 8500, 16000 };
    int bin = 1;
    float bass = 0;
    uint64_t packed[2] = {0};
    for (int i = 0; i < 16; ++i) {
        float sum = 0;
        int end = fmin(N/2, fmax(bin + 1, ceil(edges[i] * N / m->rate)));
        for (; bin < end; ++bin) {
            sum += m->power[bin];
            if (bin * m->rate / N <= 200) bass += m->power[bin];
        }
        float level = fminf(1, log1pf(100 * sqrtf(sum) / N) * 0.28f);
        m->bands[i] = fmaxf(level, m->bands[i] * 0.79f);
        packed[i/8] |= (uint64_t)(m->bands[i] * 255) << (8 * (i % 8));
    }
    float energy = sqrtf(bass) / N;
    float onset = fmaxf(0, energy - m->bassMean * 1.2f);
    m->bassMean += (energy - m->bassMean) * fminf(1, N / (0.38 * m->rate));
    m->envelope = fmaxf(m->envelope * expf(-N / (0.115 * m->rate)),
                        fminf(1, (onset * 1.6f + energy * 0.12f) / (0.055f + m->bassMean)));
    unsigned next = atomic_load(&m->cursor);
    Slot *slot = &m->slots[next % capacity];
    slot->stamp = 0;
    slot->low = packed[0];
    slot->high = packed[1];
    slot->beat = m->envelope;
    slot->stamp = (uint64_t)(fmax(0, center) * 1000000) + 1;
    m->cursor = next + 1;
}

static void process(MTAudioProcessingTapRef tap, CMItemCount requested, MTAudioProcessingTapFlags flags,
                    AudioBufferList *buffers, CMItemCount *frames, MTAudioProcessingTapFlags *output) {
    CMTimeRange range;
    *frames = 0;
    *output = 0;
    if (MTAudioProcessingTapGetSourceAudio(tap, requested, buffers, output, &range, frames) != noErr) return;
    Meter *m = MTAudioProcessingTapGetStorage(tap);
    if (!m->enabled || m->rate <= 0 || *frames <= 0 || !buffers->mNumberBuffers) {
        m->filled = 0;
        return;
    }
    if ((flags | *output) & kMTAudioProcessingTapFlag_StartOfStream) {
        m->filled = 0;
        m->bassMean = m->envelope = 0;
        memset(m->bands, 0, sizeof(m->bands));
        m->cursor = 0;
    }
    double start = CMTimeGetSeconds(range.start);
    if (!isfinite(start)) return;
    // Read in place, leaving every sample and output flag unchanged.
    for (CMItemCount i = 0; i < *frames; ++i) {
        float sum = 0;
        unsigned count = 0;
        for (unsigned b = 0; b < buffers->mNumberBuffers; ++b) {
            const AudioBuffer *buf = &buffers->mBuffers[b];
            unsigned channels = buf->mNumberChannels;
            if (!buf->mData || (i + 1) * channels > buf->mDataByteSize / sizeof(float)) continue;
            const float *samples = (const float *)buf->mData + i * channels;
            for (unsigned c = 0; c < channels; ++c) sum += samples[c];
            count += channels;
        }
        m->pcm[m->filled++] = count ? sum / count : 0;
        if (m->filled == N) {
            analyze(m, start + (i + 1 - N/2) / m->rate);
            m->filled = 0;
        }
    }
}

MTAudioProcessingTapRef rq_create_tap(void) {
    Meter *m = calloc(1, sizeof(Meter));
    if (!m) return NULL;
    m->fft = vDSP_create_fftsetup(logN, FFT_RADIX2);
    if (!m->fft) { free(m); return NULL; }
    vDSP_hann_window(m->window, N, vDSP_HANN_NORM);
    MTAudioProcessingTapCallbacks callbacks = {
        .version = kMTAudioProcessingTapCallbacksVersion_0, .clientInfo = m,
        .init = initialize, .finalize = finish, .prepare = prepare, .process = process
    };
    MTAudioProcessingTapRef tap = NULL;
    if (MTAudioProcessingTapCreate(NULL, &callbacks, kMTAudioProcessingTapCreationFlag_PostEffects, &tap)) {
        vDSP_destroy_fftsetup(m->fft);
        free(m);
        return NULL;
    }
    return tap;
}

void rq_enable_tap(MTAudioProcessingTapRef tap, bool enabled) {
    Meter *m = MTAudioProcessingTapGetStorage(tap);
    m->enabled = enabled;
}

RQSpectrum rq_spectrum(MTAudioProcessingTapRef tap, double seconds) {
    Meter *m = MTAudioProcessingTapGetStorage(tap);
    RQSpectrum result = {0};
    if (!m->enabled || !isfinite(seconds)) return result;
    unsigned end = m->cursor;
    double best = 0.125;
    for (unsigned i = 0; i < capacity && i < end; ++i) {
        Slot *slot = &m->slots[(end - 1 - i) % capacity];
        uint64_t stamp = slot->stamp;
        double distance = fabs(seconds - stamp / 1000000.0);
        if (!stamp || distance >= best) continue;
        RQSpectrum candidate = {slot->low, slot->high, slot->beat, true};
        if (stamp != slot->stamp) continue;
        best = distance;
        result = candidate;
    }
    return result;
}
