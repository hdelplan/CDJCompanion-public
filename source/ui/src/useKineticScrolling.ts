import { useEffect } from "react";

// Native touch keeps browser momentum. USB panels that report mouse/pen input
// get the same drag gesture on every vertical scroll region in the shared UI.
export function useKineticScrolling() {
  useEffect(() => {
    let frame = 0;
    let coasting: HTMLElement | null = null;
    let suppressClick = false;
    let drag: {
      id: number;
      element: HTMLElement;
      y: number;
      x: number;
      top: number;
      lastY: number;
      lastTime: number;
      velocity: number;
      scale: number;
      scrolling: boolean;
    } | null = null;
    const stop = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      coasting = null;
    };
    function release() {
      const current = drag;
      drag = null;
      if (current?.element.hasPointerCapture(current.id))
        current.element.releasePointerCapture(current.id);
    }
    function down(event: PointerEvent) {
      suppressClick =
        frame !== 0 &&
        event.target instanceof Node &&
        coasting?.contains(event.target) === true;
      stop();
      release();
      if (
        event.pointerType === "touch" ||
        !event.isPrimary ||
        event.button !== 0 ||
        !(event.target instanceof Element) ||
        event.target.closest(
          'input, textarea, select, canvas, video, audio, [contenteditable="true"], [role="slider"], [data-no-drag-scroll]',
        )
      )
        return;
      let element = event.target.closest<HTMLElement>(".screen *");
      while (element && !element.classList.contains("screen")) {
        const overflow = getComputedStyle(element).overflowY;
        if (
          /^(auto|scroll)$/.test(overflow) &&
          element.scrollHeight > element.clientHeight + 1
        )
          break;
        if (element.tagName === "DIALOG") return;
        element = element.parentElement;
      }
      if (!element || element.classList.contains("screen")) return;
      drag = {
        id: event.pointerId,
        element,
        x: event.clientX,
        y: event.clientY,
        top: element.scrollTop,
        lastY: event.clientY,
        lastTime: performance.now(),
        velocity: 0,
        scale:
          element.getBoundingClientRect().height / element.offsetHeight || 1,
        scrolling: false,
      };
    }
    function move(event: PointerEvent) {
      const current = drag;
      if (!current || current.id !== event.pointerId) return;
      if (!(event.buttons & 1)) {
        release();
        return;
      }
      const distance = event.clientY - current.y;
      if (!current.scrolling) {
        if (
          Math.abs(distance) < 10 ||
          Math.abs(distance) < Math.abs(event.clientX - current.x)
        )
          return;
        current.scrolling = true;
        suppressClick = true;
        current.element.setPointerCapture(event.pointerId);
      }
      event.preventDefault();
      const now = performance.now();
      const elapsed = now - current.lastTime;
      if (elapsed > 0) {
        const speed = (current.lastY - event.clientY) / current.scale / elapsed;
        current.velocity =
          elapsed > 100 ? speed : current.velocity * 0.35 + speed * 0.65;
      }
      current.lastY = event.clientY;
      current.lastTime = now;
      current.element.scrollTop = current.top - distance / current.scale;
    }
    function up(event: PointerEvent) {
      const current = drag;
      if (!current || current.id !== event.pointerId) return;
      release();
      if (!current.scrolling || performance.now() - current.lastTime > 100)
        return;
      coasting = current.element;
      let velocity = Math.max(-3, Math.min(3, current.velocity));
      let previous = performance.now();
      const coast = (now: number) => {
        if (
          !current.element.isConnected ||
          !current.element.getClientRects().length
        ) {
          stop();
          return;
        }
        const dt = Math.min(40, now - previous);
        previous = now;
        const before = current.element.scrollTop;
        const decay = Math.exp(-dt / 325);
        current.element.scrollTop += velocity * 325 * (1 - decay);
        velocity *= decay;
        if (
          Math.abs(velocity) < 0.02 ||
          Math.abs(current.element.scrollTop - before) < 0.1
        ) {
          stop();
          return;
        }
        frame = requestAnimationFrame(coast);
      };
      frame = requestAnimationFrame(coast);
    }
    function cancel(event: PointerEvent) {
      if (event.pointerId === drag?.id) release();
    }
    function click(event: MouseEvent) {
      if (!suppressClick || event.detail === 0) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    }
    function dragStart(event: Event) {
      if (drag) event.preventDefault();
    }
    function reset() {
      stop();
      release();
    }
    document.addEventListener("pointerdown", down, true);
    document.addEventListener("pointermove", move, {
      capture: true,
      passive: false,
    });
    document.addEventListener("pointerup", up, true);
    document.addEventListener("pointercancel", cancel, true);
    document.addEventListener("lostpointercapture", cancel, true);
    document.addEventListener("click", click, true);
    document.addEventListener("dragstart", dragStart, true);
    document.addEventListener("wheel", stop, { capture: true, passive: true });
    window.addEventListener("blur", reset);
    document.addEventListener("visibilitychange", reset);
    return () => {
      reset();
      document.removeEventListener("pointerdown", down, true);
      document.removeEventListener("pointermove", move, true);
      document.removeEventListener("pointerup", up, true);
      document.removeEventListener("pointercancel", cancel, true);
      document.removeEventListener("lostpointercapture", cancel, true);
      document.removeEventListener("click", click, true);
      document.removeEventListener("dragstart", dragStart, true);
      document.removeEventListener("wheel", stop, true);
      window.removeEventListener("blur", reset);
      document.removeEventListener("visibilitychange", reset);
    };
  }, []);
}
