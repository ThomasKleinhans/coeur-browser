// Runs in the main frame of a tab while the password module is on. Answers with
// one number, see `Form`. `tell` is given once for each page, to report the login
// that the user sends. `login` holds what to fill in.
((tell, login, force) => {
  const seen = e => {
    if (e.disabled || e.readOnly) return false;
    const { width, height } = e.getBoundingClientRect();
    if (width < 8 || height < 8) return false;
    return e.checkVisibility?.({ opacityProperty: true, visibilityProperty: true }) ?? true;
  };
  const fields = () => {
    const found = [];
    const roots = [document];
    for (const root of roots) {
      for (const e of root.querySelectorAll("*")) {
        if (e.shadowRoot) roots.push(e.shadowRoot);
        if (e.localName === "input" && /^(text|email|tel|password)$/.test(e.type) && seen(e)) found.push(e);
      }
    }
    return found;
  };
  const words = e => `${e.autocomplete} ${e.name} ${e.id} ${e.placeholder} ${e.getAttribute("aria-label") ?? ""}`;
  const named = e => /user|e-?mail|login|identif|account|compte|utilisateur|courriel/i.test(words(e));
  const code = e => /one-time|otp|totp|2fa|captcha|cvc|cvv|card/i.test(words(e));
  const find = () => {
    // Without a password field most pages have nothing to fill in.
    const all = fields();
    const secrets = all.filter(e => e.type === "password" && !code(e));
    const others = all.filter(e => e.type !== "password" && !code(e));
    const secret = secrets.find(e => e.autocomplete === "current-password") ?? secrets[0];
    let user;
    if (secret) {
      // The name comes just before the password, in the same form.
      const near = others.filter(e => e.form === secret.form
        && e.compareDocumentPosition(secret) & Node.DOCUMENT_POSITION_FOLLOWING);
      user = near.find(e => /username/.test(e.autocomplete)) ?? near.findLast(named) ?? near.at(-1);
    } else {
      user = others.find(e => /username/.test(e.autocomplete))
        ?? others.find(e => named(e) && !/search|newsletter|subscribe/i.test(words(e) + (e.form?.action ?? "")));
    }
    const created = secrets.length > 1 || secret?.autocomplete === "new-password";
    // A sign-up asks for its new password once or twice, and for no other.
    const twice = created && !secrets.some(e => e.autocomplete === "current-password")
      ? secrets.filter(e => e.autocomplete === "new-password") : [];
    return { user, secret, created, twice };
  };
  const { user, secret, created, twice } = find();
  if (tell) {
    const report = () => {
      const now = find();
      // The new password of a form that asks for it twice comes last.
      const typed = now.created ? fields().filter(e => e.type === "password").at(-1) : now.secret;
      const name = now.user?.value ?? "";
      if (typed?.value || name) tell(name, typed?.value ?? "");
    };
    addEventListener("submit", report, true);
    addEventListener("click", e => {
      if (e.isTrusted && e.composedPath().some(n => n.matches?.("button, input[type=submit], [role=button]"))) report();
    }, true);
    addEventListener("keydown", e => {
      if (e.isTrusted && e.key === "Enter" && e.composedPath()[0].localName === "input") report();
    }, true);
  }
  if (login) {
    const [name, password] = login;
    const set = (e, value) => {
      // Frameworks watch the property of the element, not the one of its class.
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(e, value);
      for (const kind of ["input", "change"]) e.dispatchEvent(new Event(kind, { bubbles: true, composed: true }));
    };
    const same = !user?.value || user.value.trim().toLowerCase() === name.trim().toLowerCase();
    if (!force && (created || !same || secret?.value)) return 5;
    if (user && name && (force || !user.value)) set(user, name);
    if (secret) for (const e of new Set([secret, ...twice])) set(e, password);
    return user || secret ? 6 : 5;
  }
  if (secret) return created ? 3 : secret.value ? 4 : 2;
  return user ? 1 : 0;
})
