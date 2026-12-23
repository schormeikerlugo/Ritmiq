#include <stdint.h>

typedef struct {
    uint32_t count;
    uint32_t index;
    uint64_t position_ms;
    uint32_t repeat_mode;
    uint32_t shuffle;
} RQQueue;

_Static_assert(sizeof(RQQueue) == 24, "Unexpected queue layout");
RQQueue rq_restore(RQQueue queue);
uint32_t rq_next(RQQueue queue, uint32_t random);
uint32_t rq_previous(RQQueue queue);

#ifdef __APPLE__
#include <TargetConditionals.h>
#if TARGET_OS_IOS
#include "Spectrum.h"
#endif
#endif
