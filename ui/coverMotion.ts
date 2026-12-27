// Animate a copy above both scrolling panes so neither clips the shared artwork.
let flight: Animation | undefined;
export function focusCover(row: HTMLElement) {
  flight?.cancel();
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const art = row.querySelector<HTMLElement>(".art");
  const sleeve = document.querySelector<HTMLElement>(".sleeve");
  if (!art || !sleeve || !art.isConnected) return;
  const from = art.getBoundingClientRect(),
    to = sleeve.getBoundingClientRect();
  const bounds = row.closest(".tracks")?.getBoundingClientRect();
  if (!bounds || from.top < bounds.top || from.bottom > bounds.bottom) return;
  const ghost = art.cloneNode(true) as HTMLElement;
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
  flight = ghost.animate(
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
      { transform: "none", borderRadius: "15px", opacity: 1, offset: 0.8 },
      { transform: "none", borderRadius: "15px", opacity: 0 },
    ],
    { duration: 420 },
  );
  flight.oncancel = flight.onfinish = () => ghost.remove();
}
