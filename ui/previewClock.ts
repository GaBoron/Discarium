// Interpolate sparse media samples at display cadence. Only the preview uses
// this estimate. Timing marks and loop boundaries always use the media clock.
export class PreviewClock {
  private listeners = new Set<(ms: number) => void>();
  private sample = 0;
  private stamp = 0;
  private changed = 0;
  time = 0;

  subscribe = (listener: (ms: number) => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  private publish(ms: number) {
    if (this.time === ms) return;
    this.time = ms;
    this.listeners.forEach((listener) => listener(ms));
  }

  reset(ms: number, now = performance.now()) {
    this.sample = ms;
    this.stamp = this.changed = now;
    this.publish(ms);
  }

  advance(ms: number, now: number, rate: number) {
    const dt = Math.max(0, now - this.stamp);
    const estimate = this.time + dt * rate;
    if (
      ms < this.sample ||
      dt > 350 ||
      (ms !== this.sample && Math.abs(ms - estimate) > 120)
    ) {
      this.reset(ms, now);
      return;
    }
    this.stamp = now;
    if (ms === this.sample) {
      // Bound extrapolation if a decoder stalls without a waiting event.
      if (now - this.changed <= 350) this.publish(estimate);
      return;
    }
    this.sample = ms;
    this.changed = now;
    // Ease out small clock jitter without reversing the sweep.
    const correction = (ms - estimate) * (1 - Math.exp(-dt / 70));
    this.publish(Math.max(this.time, estimate + correction));
  }
}
