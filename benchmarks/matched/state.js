(async () => {
  const id = Number(new URLSearchParams(location.search).get("tab"));
  if (id !== 1 && id !== 8) return;
  const editor = document.querySelector("textarea") || document.createElement("textarea");
  if (id === 1) {
    editor.name = "matched-probe";
    document.querySelector("main").prepend(editor);
  }
  const response = await fetch("/state-seed?tab=" + id, {cache: "no-store"});
  if (!response.ok) return;
  const first = (await response.text()) === "first";
  if (first) {
    editor.value = "fixture-only draft";
    editor.dispatchEvent(new Event("input", {bubbles: true}));
    history.pushState({fixture: "same-url"}, "", location.href);
    sessionStorage.setItem("matched-probe", "present");
    window.matchedProbe = true;
    if (id === 1) window.scrollTo(0, 600);
  }
  const send = async stage => {
    await fetch("/state-sample?tab=" + id, {
      method: "POST",
      body: JSON.stringify({
        stage,
        title: document.title,
        historyLength: history.length,
        historyState: history.state?.fixture === "same-url",
        draft: editor.value === "fixture-only draft",
        sessionStorage: sessionStorage.getItem("matched-probe") === "present",
        jsHeap: window.matchedProbe === true,
        scroll: Math.round(window.scrollY),
      }),
    });
  };
  if (id === 8) {
    await send("initial");
    for (let attempt = 0; attempt < 120; attempt++) {
      await new Promise(resolve => setTimeout(resolve, 750));
      const check = await fetch("/retained-probe", {cache: "no-store"});
      if (check.status === 200) {
        await send("retained");
        break;
      }
    }
  } else {
    await new Promise(resolve => setTimeout(resolve, first ? 0 : 350));
    await send(first ? "initial" : "restored");
  }
})();
