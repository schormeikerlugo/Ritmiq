//! Portable queue transitions. The host owns the ordered media and clock.
//! Inputs and results cross the C ABI by value; no shared allocation.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Queue {
    pub count: u32,
    pub index: u32,
    pub position_ms: u64,
    pub repeat_mode: u32, // 0 off, 1 all, 2 one
    pub shuffle: u32,
}

#[no_mangle]
pub extern "C" fn rq_restore(mut q: Queue) -> Queue {
    if q.count == 0 {
        return Queue::default();
    }
    if q.index >= q.count {
        q.index = 0;
        q.position_ms = 0;
    }
    q.repeat_mode %= 3;
    q.shuffle = u32::from(q.shuffle != 0);
    q
}

/// Returns count as an end-of-queue sentinel. The caller retains the last index.
#[no_mangle]
pub extern "C" fn rq_next(q: Queue, random: u32) -> u32 {
    let q = rq_restore(q);
    if q.count == 0 || q.repeat_mode == 2 {
        return q.index;
    }
    if q.shuffle != 0 {
        if q.count == 1 {
            return 0;
        }
        let candidate = random % (q.count - 1);
        return candidate + u32::from(candidate >= q.index);
    }
    if q.index + 1 == q.count && q.repeat_mode == 1 {
        return 0;
    }
    q.index + 1
}

#[no_mangle]
pub extern "C" fn rq_previous(q: Queue) -> u32 {
    let q = rq_restore(q);
    if q.position_ms > 3000 {
        q.index
    } else {
        q.index.saturating_sub(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_corrupt_snapshots() {
        let mut q = Queue {
            index: 10,
            position_ms: 9999,
            ..Default::default()
        };
        assert_eq!(rq_next(q, 0), 0);
        assert_eq!(rq_restore(q), Queue::default());
        q.count = 3;
        assert_eq!(
            rq_restore(q),
            Queue {
                count: 3,
                ..Default::default()
            }
        );
    }

    #[test]
    fn three_tracks_stop_loop_and_repeat() {
        let mut q = Queue {
            count: 3,
            ..Default::default()
        };
        for expected in [1, 2, 3] {
            let next = rq_next(q, 0);
            assert_eq!(next, expected);
            if next < q.count {
                q.index = next;
            }
        }
        q.repeat_mode = 1;
        assert_eq!(rq_next(q, 0), 0);
        q.repeat_mode = 2;
        assert_eq!(rq_next(q, 0), 2);
    }

    #[test]
    fn previous_restarts_only_after_three_seconds() {
        let mut q = Queue {
            count: 3,
            index: 2,
            position_ms: 3000,
            ..Default::default()
        };
        assert_eq!(rq_previous(q), 1);
        q.position_ms += 1;
        assert_eq!(rq_previous(q), 2);
        assert_eq!(rq_restore(q), q);
    }

    #[test]
    fn shuffle_skips_current_and_stays_in_range() {
        for count in 1..40 {
            for index in 0..count {
                let q = Queue {
                    count,
                    index,
                    shuffle: 1,
                    ..Default::default()
                };
                for seed in [0, index, count, u32::MAX] {
                    let next = rq_next(q, seed);
                    assert!(next < count && (count == 1 || next != index));
                }
            }
        }
    }
}
