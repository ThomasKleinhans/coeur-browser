// Fills in a card or an address when the user asks for it. `list` holds names and
// values in turn. The names are those of the HTML attribute `autocomplete`.
// Answers with the number of fields that took something.
(list => {
  const own = {};
  for (let i = 0; i < list.length; i += 2) own[list[i]] = list[i + 1].trim();
  const month = own["cc-exp-month"]?.padStart(2, "0");
  let year = own["cc-exp-year"];
  if (year?.length === 2) year = `20${year}`;
  if (month) own["cc-exp-month"] = month;
  if (year) own["cc-exp-year"] = year;
  if (month && year) own["cc-exp"] = `${month}/${year.slice(-2)}`;
  own["cc-number"] = own["cc-number"]?.replace(/[\s-]/g, "");
  const join = (names, between) => names.map(name => own[name]).filter(Boolean).join(between);
  if (!own["cc-number"]) {
    own.name = join(["given-name", "additional-name", "family-name"], " ");
    own["street-address"] = join(["address-line1", "address-line2", "address-line3"], "\n");
    own["country-name"] = own.country;
  }
  // The first one that fits decides, whether there is a value for it or not.
  const guesses = [
    [null, /search|recherche|newsletter|password|mot de passe|coupon|promo|gift|captcha|one-time|otp|user.?name|log.?in/],
    ["cc-csc", /cvc|cvv|csc|security.?code|cryptogram|code.?de.?s[eé]curit/],
    ["cc-number", /card.?(number|num|no\b)|cc.?(number|num|no\b)|num[eé]?ro.{0,8}carte/],
    ["cc-name", /card.?holder|name.?on.?card|cc.?name|titulaire/],
    ["cc-exp-month", /(exp|card|cc).{0,14}(month|mois|\bmm\b(?! ?\/))/],
    ["cc-exp-year", /(exp|card|cc).{0,14}(year|ann[eé]e|(?<!\/ ?)\byy(yy)?\b)/],
    ["cc-exp", /\bexp|mm ?\/ ?(yy|aa)/],
    ["cc-type", /card.?type|cc.?type/],
    ["email", /e-?mail|courriel/],
    ["tel", /phone|\btel|mobile|portable/],
    ["postal-code", /zip|post.?(al)?.?code|code.?postal|\bcp\b/],
    ["given-name", /first.?name|given.?name|pr[eé]nom/],
    ["additional-name", /middle.?name/],
    ["family-name", /last.?name|family.?name|surname|nom.?de.?famille/],
    ["organization", /company|organi[sz]ation|soci[eé]t[eé]|entreprise/],
    ["address-line3", /(address|adresse).{0,8}3/],
    ["address-line2", /(address|adresse).{0,8}2|apartment|appartement|suite\b|compl[eé]ment/],
    ["address-line1", /address|adresse|street|\brue\b/],
    ["address-level2", /city|town|\bville|locality/],
    ["address-level1", /\bstate|province|region|r[eé]gion/],
    ["country", /country|\bpays/],
    ["name", /full.?name|your.?name|\bname\b|\bnom\b/],
  ];
  const seen = e => {
    if (e.disabled || e.readOnly) return false;
    const { width, height } = e.getBoundingClientRect();
    if (width < 8 || height < 8) return false;
    return e.checkVisibility?.({ opacityProperty: true, visibilityProperty: true }) ?? true;
  };
  const wanted = e => {
    const token = e.autocomplete.split(" ").findLast(word => word in own || /^(cc-|address-|street-|postal-|country|tel|email|.*name)/.test(word));
    if (token) return token.startsWith("tel") ? "tel" : token;
    const words = `${e.name} ${e.id} ${e.placeholder ?? ""} ${e.getAttribute("aria-label") ?? ""} ${e.labels?.[0]?.textContent ?? ""}`;
    return guesses.find(([, sign]) => sign.test(words.toLowerCase()))?.[0];
  };
  const set = (e, value) => {
    // Frameworks watch the property of the element, not the one of its class.
    const kind = { input: HTMLInputElement, select: HTMLSelectElement, textarea: HTMLTextAreaElement }[e.localName];
    Object.getOwnPropertyDescriptor(kind.prototype, "value").set.call(e, value);
    for (const kind of ["input", "change"]) e.dispatchEvent(new Event(kind, { bubbles: true, composed: true }));
    return true;
  };
  const same = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();
  const pick = (e, name, value) => {
    const forms = [value];
    if (name === "cc-exp-month") forms.push(String(Number(value)));
    if (name === "cc-exp-year") forms.push(value.slice(-2));
    if (name.startsWith("country") && /^[a-z]{2}$/i.test(value)) {
      for (const language of [document.documentElement.lang || "en", "en", "fr"]) {
        try { forms.push(new Intl.DisplayNames([language], { type: "region" }).of(value.toUpperCase())); } catch {}
      }
    }
    const option = [...e.options].find(o => !o.disabled && forms.some(form => same(o.value, form) || same(o.text, form)));
    return option ? set(e, option.value) : false;
  };
  const found = [];
  const roots = [document];
  for (const root of roots) {
    for (const e of root.querySelectorAll("*")) {
      if (e.shadowRoot) roots.push(e.shadowRoot);
      const typed = e.localName === "input" && /^(text|email|tel|number|password|month)$/.test(e.type);
      if ((typed || e.localName === "select" || e.localName === "textarea") && seen(e)) found.push(e);
    }
  }
  let taken = 0;
  for (const e of found) {
    const name = wanted(e);
    let value = name && own[name];
    if (!value || (e.type === "password" && name !== "cc-csc")) continue;
    if (e.localName === "select") {
      taken += pick(e, name, value);
      continue;
    }
    // What the user typed stays.
    if (e.value) continue;
    if (e.type === "month") value = `${year}-${month}`;
    else if (name === "cc-exp-year" && e.maxLength === 2) value = value.slice(-2);
    else if (name === "cc-exp" && /yyyy|aaaa/i.test(e.placeholder)) value = `${month}/${year}`;
    else if (e.localName === "input") value = value.replaceAll("\n", ", ");
    taken += set(e, value);
  }
  return taken;
})
