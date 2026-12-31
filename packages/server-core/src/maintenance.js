// One timer per task. Never overlap slow runs. Any new work resets the delay.
export function maintenance(task, { initial, minimum, maximum, schedule = setTimeout }) {
  let stopped = false, running = false, wake = false, delay = minimum, timer;
  function arm(ms) {
    if (stopped) return;
    timer = schedule(run, ms);
    timer?.unref?.();
  }
  async function run() {
    if (stopped || running) return;
    running = true;
    let active = false;
    try {
      active = await task();
    } catch {
      console.warn('[maintenance] Se reintentará la sincronización.');
    } finally {
      running = false;
      delay = active || wake ? minimum : Math.min(maximum, delay * 2);
      wake = false;
      arm(delay);
    }
  }
  arm(initial);
  return {
    wake() {
      if (running) {
        wake = true;
        return;
      }
      if (delay === minimum) return;
      clearTimeout(timer);
      delay = minimum;
      arm(minimum);
    },
    stop() {
      stopped = true;
      clearTimeout(timer);
    },
  };
}
