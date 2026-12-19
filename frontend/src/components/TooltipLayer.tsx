import { useEffect, useLayoutEffect, useRef, useState } from "react";

interface TipState {
  text: string;
  rect: { left: number; top: number; width: number; height: number };
}

const SHOW_DELAY = 260;
const MARGIN = 8;
const GAP = 8;

/**
 * Finds the tooltip target for a point in the document. Returns null when the
 * nearest element under the point carries a native `title` (for example a
 * truncated path): in that case the native title reveals the full value
 * instead of stacking a second bubble on top of it.
 */
function tipTargetForElement(element: Element | null): HTMLElement | null {
  if (!element) return null;
  const target = element.closest<HTMLElement>("[data-tooltip]");
  if (!target) return null;
  const text = target.getAttribute("data-tooltip");
  if (!text || text.trim() === "") return null;
  const native = element.closest("[title]");
  if (native && (native === target || target.contains(native))) return null;
  return target;
}

function findTipTarget(node: EventTarget | null): HTMLElement | null {
  return node instanceof Element ? tipTargetForElement(node) : null;
}

/**
 * Single hover/focus tooltip layer for elements carrying `data-tooltip`.
 * Keeps the DOM clean (no wrapper nodes) and positions itself inside the
 * window above the anchor, falling back to below when there is no room.
 *
 * Hover is resolved from pointer coordinates so disabled controls (which do
 * not dispatch mouse events in Chromium) still show their explanation.
 */
export function TooltipLayer() {
  const [tip, setTip] = useState<TipState | null>(null);
  const bubbleRef = useRef<HTMLDivElement | null>(null);
  const activeRef = useRef<HTMLElement | null>(null);
  const hoverRef = useRef<HTMLElement | null>(null);
  const showTimer = useRef<number | null>(null);

  useEffect(() => {
    const clearShowTimer = () => {
      if (showTimer.current !== null) {
        window.clearTimeout(showTimer.current);
        showTimer.current = null;
      }
    };

    const hide = () => {
      clearShowTimer();
      activeRef.current = null;
      setTip(null);
    };

    const showFor = (element: HTMLElement, delay: number) => {
      const text = (element.getAttribute("data-tooltip") ?? "").trim();
      if (!text) return;
      if (activeRef.current === element) return;
      clearShowTimer();
      activeRef.current = element;
      setTip(null);
      const present = () => {
        showTimer.current = null;
        if (activeRef.current !== element || !element.isConnected) return;
        const live = (element.getAttribute("data-tooltip") ?? "").trim();
        if (!live) return;
        const rect = element.getBoundingClientRect();
        if (rect.width === 0 && rect.height === 0) return;
        setTip({
          text: live,
          rect: { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
        });
      };
      if (delay <= 0) {
        present();
      } else {
        showTimer.current = window.setTimeout(present, delay);
      }
    };

    const releaseHover = () => {
      const previous = hoverRef.current;
      hoverRef.current = null;
      if (previous && activeRef.current === previous) hide();
    };

    const onPointerMove = (event: PointerEvent) => {
      if (event.pointerType && event.pointerType !== "mouse" && event.pointerType !== "pen") {
        return;
      }
      const candidate = tipTargetForElement(
        document.elementFromPoint(event.clientX, event.clientY),
      );
      const previous = hoverRef.current;
      if (candidate === previous) return;
      hoverRef.current = candidate;
      if (!candidate) {
        // A hover tooltip that just ended hides; a focused tooltip stays put.
        if (previous && activeRef.current === previous) hide();
        return;
      }
      if (activeRef.current === candidate) return;
      showFor(candidate, SHOW_DELAY);
    };

    const onPointerLeave = () => {
      releaseHover();
    };

    const onFocusIn = (event: FocusEvent) => {
      const target = findTipTarget(event.target);
      if (!target) return;
      // Mouse clicks focus buttons too; only keyboard-visible focus opens the
      // tooltip immediately. Programmatic and assistive focus fall through.
      if (event.target instanceof Element) {
        try {
          if (!event.target.matches(":focus-visible")) return;
        } catch {
          // Older engines without :focus-visible still show the hint.
        }
      }
      showFor(target, 0);
    };

    const onFocusOut = (event: FocusEvent) => {
      const from = findTipTarget(event.target);
      if (!from) return;
      if (hoverRef.current === from) return;
      if (activeRef.current === from) hide();
    };

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") hide();
    };

    const onScroll = () => {
      hoverRef.current = null;
      hide();
    };
    const onPointerDown = () => hide();

    window.addEventListener("pointermove", onPointerMove, { passive: true });
    document.documentElement.addEventListener("pointerleave", onPointerLeave);
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("input", hide, true);
    document.addEventListener("scroll", onScroll, true);
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("blur", hide);
    return () => {
      clearShowTimer();
      window.removeEventListener("pointermove", onPointerMove);
      document.documentElement.removeEventListener("pointerleave", onPointerLeave);
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("input", hide, true);
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("blur", hide);
    };
  }, []);

  useLayoutEffect(() => {
    if (!tip) return;
    const bubble = bubbleRef.current;
    if (!bubble) return;
    const { rect } = tip;
    const width = bubble.offsetWidth;
    const height = bubble.offsetHeight;
    const viewportWidth = window.innerWidth;
    const viewportHeight = window.innerHeight;

    const left = Math.max(
      MARGIN,
      Math.min(rect.left + rect.width / 2 - width / 2, viewportWidth - width - MARGIN),
    );
    let top = rect.top - height - GAP;
    if (top < MARGIN) {
      top = rect.top + rect.height + GAP;
      if (top + height > viewportHeight - MARGIN) {
        top = Math.max(MARGIN, viewportHeight - height - MARGIN);
      }
    }
    bubble.style.left = `${Math.round(left)}px`;
    bubble.style.top = `${Math.round(top)}px`;
  }, [tip]);

  if (!tip) return null;
  return (
    <div ref={bubbleRef} className="tooltip-bubble" role="tooltip">
      {tip.text}
    </div>
  );
}
