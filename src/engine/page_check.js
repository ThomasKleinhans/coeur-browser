// Runs in each frame of a tab that is about to sleep. Answers with one number,
// see `Verdict`. Nothing the page contains leaves it.
(leaving => {
  if (leaving) {
    // The question a page gets before it is closed, to protect unsaved work.
    const event = document.createEvent("BeforeUnloadEvent");
    event.initEvent("beforeunload", false, true);
    dispatchEvent(event);
    return event.defaultPrevented || event.returnValue !== "" ? 5 : 0;
  }
  if (!navigator.onLine) return 6;
  if (document.pictureInPictureElement || navigator.mediaSession?.playbackState === "playing") return 3;
  if (document.contentType === "application/pdf") return 4;
  const used = navigator.userActivation.hasBeenActive;
  // Going back to a page fills its fields again without any input.
  const filled = used || performance.getEntriesByType("navigation")[0]?.type === "back_forward";
  const view = innerWidth * innerHeight;
  const edited = {
    INPUT(e) {
      if (/^(hidden|button|submit|reset|image)$/.test(e.type)) return false;
      if (e.type === "checkbox" || e.type === "radio") return e.checked !== e.defaultChecked;
      if (e.type === "file") return e.files.length > 0;
      // These have a value of their own when the page gives none.
      if (/^(range|color)$/.test(e.type) && !e.defaultValue) return used;
      return e.value !== e.defaultValue;
    },
    TEXTAREA: e => e.value !== e.defaultValue,
    SELECT(e) {
      const options = [...e.options];
      if (options.some(o => o.defaultSelected)) return options.some(o => o.selected !== o.defaultSelected);
      return e.multiple ? e.selectedIndex >= 0 : e.selectedIndex > 0;
    },
  };
  let paused = false;
  const roots = [document];
  for (const root of roots) {
    for (const e of root.querySelectorAll("*")) {
      if (e.shadowRoot) roots.push(e.shadowRoot);
      if (e instanceof HTMLMediaElement) {
        // A silent loop is decoration.
        if (!e.paused && !e.ended && !(e.muted && e.loop)) return 3;
        paused ||= e.currentTime > 0;
      } else if ((e.localName === "embed" || e.localName === "object") && e.type === "application/pdf") {
        return 4;
      } else if (filled && edited[e.tagName]?.(e)) {
        return 2;
      } else if (used && e.isContentEditable && !e.parentElement?.isContentEditable && e.textContent.trim()) {
        return 2;
      } else if (used && e.localName === "canvas") {
        // Games, drawings and maps keep their state in the page.
        const { width, height } = e.getBoundingClientRect();
        if (width * height > 0 && width * height * 4 >= view) return 4;
      }
    }
  }
  return paused ? 1 : 0;
})
