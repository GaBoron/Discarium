import { useLayoutEffect, useRef } from "react";
import type { Cue } from "../../lyrics/lyrics";
import { Spring } from "./pluginMotion";

type Row = {
  y: Spring;
  scale: Spring;
  target: number;
  waitUntil: number;
};

// WebView counterpart of ViewportMotion and LyricStaggerSpacing. Keep the
// measured DOM positions separate from the springs, including across seeks.
export function usePreviewScroll(
  focus: number,
  reduced: boolean,
  lines: Cue[],
  active: string,
) {
  const panel = useRef<HTMLDivElement>(null);
  const states = useRef(new Map<string, Row>());
  const previous = useRef(focus);
  const lastFrame = useRef(0);
  useLayoutEffect(() => {
    const box = panel.current!;
    const nodes = Array.from(
      box.querySelectorAll<HTMLElement>(".preview-line"),
    );
    const lead = nodes.findIndex((n) => n.dataset.focus === "true");
    if (lead < 0) return;
    const live = new Set(nodes.map((n) => n.dataset.id!));
    for (const key of states.current.keys())
      if (!live.has(key)) states.current.delete(key);
    const seek = Math.abs(focus - previous.current) > 1;
    let changed = previous.current !== focus;
    previous.current = focus;
    let frame = 0;
    function measure() {
      cancelAnimationFrame(frame);
      const last = performance.now();
      const height = box.clientHeight;
      const anchor = nodes[lead];
      // Keep simultaneous lead and backing lines together when they fit.
      const sounding = nodes.filter((node) => node.dataset.active === "true");
      const top = sounding[0]?.offsetTop ?? anchor.offsetTop;
      const tail = sounding.at(-1) ?? anchor;
      const bottom = tail.offsetTop + tail.offsetHeight;
      const preferred =
        height * 0.42 - anchor.offsetHeight / 2 - anchor.offsetTop;
      const origin = Math.min(
        height * 0.08 - top,
        Math.max(height * 0.88 - bottom, preferred),
      );
      const rows = nodes.map((node, index) => {
        const top = node.offsetTop;
        const target = top + origin;
        const key = node.dataset.id!;
        const lit = node.dataset.active === "true";
        const scale = lit ? 1 : 0.97;
        let state = states.current.get(key);
        if (!state || reduced) {
          state = {
            y: new Spring(target),
            scale: new Spring(scale),
            target,
            waitUntil: 0,
          };
          states.current.set(key, state);
        } else if (changed && state.target !== target) {
          const delay =
            seek || lit ? 0 : Math.min(6, Math.abs(index - lead)) * 45;
          state.waitUntil = Math.min(
            state.waitUntil > last ? state.waitUntil : Infinity,
            last + delay,
          );
        }
        return { node, state, top, target, scale, height: node.offsetHeight };
      });
      changed = false;
      function draw() {
        const now = performance.now();
        const dt = lastFrame.current
          ? Math.min(0.064, (now - lastFrame.current) / 1000)
          : 0;
        lastFrame.current = now;
        let moving = false;
        for (const { state, target, scale } of rows) {
          if (now >= state.waitUntil) state.target = target;
          state.y.step(
            state.target,
            dt,
            seek ? 90 : 76,
            seek ? 15 : Math.sqrt(76) * 1.44,
          );
          state.scale.step(scale, dt, 90, 18);
          if (
            Math.abs(state.y.value - target) > 0.03 ||
            Math.abs(state.y.velocity) > 0.1 ||
            Math.abs(state.scale.value - scale) > 0.0005 ||
            now < state.waitUntil
          )
            moving = true;
        }
        // Protect wrapped lines during the delayed wave, working out from the lead.
        for (const direction of [-1, 1]) {
          for (let i = lead + direction; rows[i]; i += direction) {
            const row = rows[i],
              neighbour = rows[i - direction];
            const bound =
              neighbour.state.y.value +
              direction * ((direction > 0 ? neighbour : row).height - 8);
            if (direction * (row.state.y.value - bound) < 0) {
              row.state.y.value = bound;
              row.state.y.velocity = neighbour.state.y.velocity;
            }
          }
        }
        for (const { node, state, top } of rows) {
          node.style.transform = `translate3d(0,${state.y.value - top}px,0) scale(${state.scale.value})`;
        }
        if (moving) frame = requestAnimationFrame(draw);
        else lastFrame.current = 0;
      }
      draw();
    }
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    nodes.forEach((node) => observer.observe(node));
    return () => {
      observer.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [focus, reduced, lines, active]);
  return panel;
}
