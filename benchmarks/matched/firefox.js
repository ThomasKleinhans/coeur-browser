const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
const url = id => origin + "/workload?tab=" + id;
const keep = id => [0, 8, 9].includes(id % 10);
const ids = Array.from({length: 50}, (_, i) => i + 1);
const tabIds = [];

async function until(check, timeout = 30000) {
  const end = performance.now() + timeout;
  do {
    const value = await check();
    if (value) return value;
    await delay(10);
  } while (performance.now() < end);
  throw new Error("Firefox tab transition timed out");
}

async function assertResidency() {
  const tabs = await browser.tabs.query({currentWindow: true});
  if (tabs.length !== 50 || !tabs.find(tab => tab.active && tab.url === url(50))) {
    throw new Error("Expected 50 fixture tabs with tab 50 active");
  }
  const byUrl = new Map(tabs.map(tab => [tab.url, tab]));
  if (ids.some(id => byUrl.get(url(id))?.discarded !== !keep(id))) {
    throw new Error("Firefox discarded a different set of tabs");
  }
  return ids.filter(id => byUrl.get(url(id)).discarded);
}

async function report(value) {
  const response = await fetch(origin + "/matched-result", {
    method: "POST",
    headers: {"X-Bench-Token": token},
    body: JSON.stringify(value),
  });
  if (!response.ok) throw new Error("Could not report Firefox result");
}

async function run() {
  const tabs = await browser.tabs.query({currentWindow: true});
  if (tabs.length !== 1) throw new Error("Expected one fresh WebDriver tab");
  for (const id of ids) {
    const tab = id === 1
      ? await browser.tabs.update(tabs[0].id, {url: url(id)})
      : await browser.tabs.create({url: url(id), active: true});
    tabIds[id] = tab.id;
    await until(async () => {
      const current = await browser.tabs.get(tab.id);
      return current.status === "complete" && current.title === "Memory fixture " + id;
    });
  }
  const discarded = ids.filter(id => !keep(id));
  await browser.tabs.discard(discarded.map(id => tabIds[id]));
  await assertResidency();

  const start = performance.now();
  // Register before activation so the initial cached title cannot look ready.
  let loaded = false;
  function onUpdate(id, change, tab) {
    if (id === tabIds[1] && change.status === "complete" && !tab.discarded) loaded = true;
  }
  browser.tabs.onUpdated.addListener(onUpdate);
  let restoreMs;
  try {
    await browser.tabs.update(tabIds[1], {active: true});
    await until(() => loaded);
    restoreMs = performance.now() - start;
  } finally {
    browser.tabs.onUpdated.removeListener(onUpdate);
  }
  await delay(750);
  await browser.tabs.update(tabIds[50], {active: true});
  await browser.tabs.discard(tabIds[1]);
  await report({restore_ms: restoreMs, discarded: await assertResidency()});
}

run().catch(error => report({error: String(error)}));
