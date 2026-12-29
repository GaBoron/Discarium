const tip = document.createElement("div");
tip.className = "tip";
tip.popover = "manual";
tip.setAttribute("role", "tooltip");
document.body.append(tip);
let current: HTMLElement | null = null;
let timer: number | undefined;

function hide() {
  clearTimeout(timer);
  current = null;
  tip.hidePopover();
}

function show(event: Event) {
  const target = event.target;
  const anchor =
    target instanceof Element
      ? target.closest<HTMLElement>("button[aria-label], [data-tip]")
      : null;
  if (anchor === current) return;
  hide();
  if (
    !anchor ||
    (event.type === "focusin" && !anchor.matches(":focus-visible"))
  )
    return;
  current = anchor;
  timer = window.setTimeout(() => {
    if (!anchor.isConnected) return hide();
    tip.textContent = anchor.dataset.tip || anchor.ariaLabel;
    tip.showPopover();
    const box = anchor.getBoundingClientRect();
    const x = box.left + (box.width - tip.offsetWidth) / 2;
    const y = box.bottom + 8;
    tip.style.left =
      Math.max(6, Math.min(x, innerWidth - tip.offsetWidth - 6)) + "px";
    tip.style.top =
      (y + tip.offsetHeight + 6 <= innerHeight
        ? y
        : box.top - tip.offsetHeight - 8) + "px";
  }, 360);
}

document.addEventListener("pointerover", show);
document.addEventListener("focusin", show);
document.documentElement.addEventListener("pointerleave", hide);
for (const event of ["pointerdown", "keydown", "scroll", "focusout", "close"])
  document.addEventListener(event, hide, true);
window.addEventListener("blur", hide);
window.addEventListener("resize", hide);
