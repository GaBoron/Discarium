// Animate a copy above both scrolling panes so neither clips the shared artwork.
let flight: { animation: Animation; ghost: HTMLElement } | undefined;
export function focusCover(row?: HTMLElement) {
  flight?.animation.cancel();
  flight?.ghost.remove();
  flight = undefined;
  if (!row) return;
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const art = row.querySelector<HTMLElement>(".art");
  const sleeve = document.querySelector<HTMLElement>(
    ".editor > .column:last-of-type .sleeve",
  );
  if (!art || !sleeve || !art.isConnected) return;
  const from = art.getBoundingClientRect(),
    to = sleeve.getBoundingClientRect();
  const bounds = row.closest(".tracks")?.getBoundingClientRect();
  if (!bounds || from.top < bounds.top || from.bottom > bounds.bottom) return;
  const ghost = art.cloneNode(true) as HTMLElement;
  ghost.classList.add("cover-flight");
  ghost.setAttribute("aria-hidden", "true");
  Object.assign(ghost.style, {
    position: "fixed",
    left: to.x + "px",
    top: to.y + "px",
    width: to.width + "px",
    height: to.height + "px",
    pointerEvents: "none",
    zIndex: 5,
    transformOrigin: "0 0",
  });
  document.body.append(ghost);
  const scale = from.width / to.width;
  const animation = ghost.animate(
    [
      {
        transform:
          "translate(" +
          (from.x - to.x) +
          "px," +
          (from.y - to.y) +
          "px) scale(" +
          scale +
          ")",
        borderRadius: 9 / scale + "px",
        opacity: 1,
        easing: "cubic-bezier(.22,.73,.2,1)",
      },
      { transform: "none", borderRadius: "15px", opacity: 1 },
    ],
    { duration: 420 },
  );
  flight = { animation, ghost };
  animation.oncancel = animation.onfinish = () => {
    ghost.remove();
    if (flight?.animation === animation) flight = undefined;
  };
}
