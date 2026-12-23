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

function tipTextFor(element: HTMLElement): string {
  return (element.getAttribute("data-tooltip") ?? "").trim();
}

function sameRect(a: TipState["rect"], b: DOMRect): boolean {
  return (
    a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height
  );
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
  const focusRef = useRef<HTMLElement | null>(null);
  const showTimer = useRef<number | null>(null);

  useEffect(() => {
    const clearShowTimer = () => {
      if (showTimer.current !== null) {
        window.clearTimeout(showTimer.current);
        showTimer.current = null;
      }
    };

    const hideTooltip = () => {
      clearShowTimer();
      activeRef.current = null;
      setTip(null);
    };

    const refreshActive = () => {
      const element = activeRef.current;
      if (!element) return;
      if (!element.isConnected) {
        hideTooltip();
        if (hoverRef.current && !hoverRef.current.isConnected) hoverRef.current = null;
        if (focusRef.current && !focusRef.current.isConnected) focusRef.current = null;
        return;
      }
      const live = tipTextFor(element);
      if (!live) {
        hideTooltip();
        return;
      }
      const rect = element.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) {
        setTip(null);
        return;
      }
      setTip((current) => {
        if (!current) return current;
        if (current.text === live && sameRect(current.rect, rect)) return current;
        return {
          text: live,
          rect: { left: rect.left, top: rect.top, width: rect.width, height: rect.height },
        };
      });
    };

    const showFor = (element: HTMLElement, delay: number) => {
      const text = tipTextFor(element);
      if (!text) return;
      if (activeRef.current === element) {
        refreshActive();
        return;
      }
      clearShowTimer();
      activeRef.current = element;
      setTip(null);
      const present = () => {
        showTimer.current = null;
        if (activeRef.current !== element || !element.isConnected) return;
        const live = tipTextFor(element);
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

    // Hover ended while the hovered element was showing a tooltip: restore the
    // keyboard-focused target if one is still valid, otherwise hide.
    const restoreFocusOrHide = () => {
      const focus = focusRef.current;
      if (focus && focus !== activeRef.current && focus.isConnected && tipTextFor(focus)) {
        showFor(focus, 0);
      } else if (!focus || focus === activeRef.current) {
        hideTooltip();
      }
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
        if (previous && activeRef.current === previous) restoreFocusOrHide();
        return;
      }
      if (activeRef.current === candidate) return;
      showFor(candidate, SHOW_DELAY);
    };

    const onPointerLeave = () => {
      const previous = hoverRef.current;
      hoverRef.current = null;
      if (previous && activeRef.current === previous) restoreFocusOrHide();
    };

    const onFocusIn = (event: FocusEvent) => {
      const target = findTipTarget(event.target);
      if (!target) return;
      // Mouse clicks focus buttons too; only keyboard-visible focus opens the
      // tooltip immediately. Programmatic and assistive focus falls through.
      const focused = document.activeElement;
      if (focused instanceof Element) {
        try {
          if (!focused.matches(":focus-visible")) return;
        } catch {
          // Older engines without :focus-visible still show the hint.
        }
      }
      focusRef.current = target;
      if (hoverRef.current === target) return;
      showFor(target, 0);
    };

    const onFocusOut = (event: FocusEvent) => {
      const from = findTipTarget(event.target);
      if (!from) return;
      if (focusRef.current === from) focusRef.current = null;
      if (hoverRef.current === from && hoverRef.current !== null) {
        // Focus left but the pointer is still over this element.
        showFor(from, 0);
        return;
      }
      if (activeRef.current === from) {
        const hover = hoverRef.current;
        if (hover && hover.isConnected && tipTextFor(hover)) showFor(hover, 0);
        else hideTooltip();
      }
    };

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") hideTooltip();
    };

    const onScroll = () => {
      hoverRef.current = null;
      hideTooltip();
    };
    const onPointerDown = () => {
      hoverRef.current = null;
      hideTooltip();
    };
    const onInput = () => {
      hoverRef.current = null;
      hideTooltip();
    };

    // Keep an open tooltip in sync with DOM updates (attribute changes, target
    // removal during page navigation) and viewport resizes.
    const observer = new MutationObserver(() => refreshActive());
    observer.observe(document.documentElement, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: ["data-tooltip"],
    });

    window.addEventListener("pointermove", onPointerMove, { passive: true });
    document.documentElement.addEventListener("pointerleave", onPointerLeave);
    document.addEventListener("focusin", onFocusIn);
    document.addEventListener("focusout", onFocusOut);
    document.addEventListener("keydown", onKeyDown, true);
    document.addEventListener("input", onInput, true);
    document.addEventListener("scroll", onScroll, true);
    document.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("blur", hideTooltip);
    window.addEventListener("resize", refreshActive);
    return () => {
      clearShowTimer();
      observer.disconnect();
      window.removeEventListener("pointermove", onPointerMove);
      document.documentElement.removeEventListener("pointerleave", onPointerLeave);
      document.removeEventListener("focusin", onFocusIn);
      document.removeEventListener("focusout", onFocusOut);
      document.removeEventListener("keydown", onKeyDown, true);
      document.removeEventListener("input", onInput, true);
      document.removeEventListener("scroll", onScroll, true);
      document.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("blur", hideTooltip);
      window.removeEventListener("resize", refreshActive);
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
