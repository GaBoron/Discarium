export const ROW_HEIGHT = 70;
const overscan = 6;

export function trackWindow(count: number, top: number, height: number) {
  const first = Math.max(
    0,
    Math.floor(
      Math.min(top, Math.max(0, count * ROW_HEIGHT - height)) / ROW_HEIGHT,
    ),
  );
  const start = Math.max(0, first - overscan);
  const end = Math.min(
    count,
    first + Math.ceil(height / ROW_HEIGHT) + 1 + overscan,
  );
  return {
    start,
    end,
    before: start * ROW_HEIGHT,
    after: (count - end) * ROW_HEIGHT,
  };
}
