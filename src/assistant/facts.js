// Describes a control for `facts.rs`. Runs in a world of its own: the page sees
// neither the call nor its result, and cannot change the functions used here.
function (hit) {
  const target = this.nodeType === 1 ? this : this.parentElement;
  if (!target) return null;
  const up = (node) => node.parentElement ||
    (node.getRootNode() instanceof ShadowRoot ? node.getRootNode().host : null);
  const holds = (outer, inner) => {
    for (let node = inner; node; node = up(node)) if (node === outer) return true;
    return false;
  };
  const near = (selector) => {
    for (let node = target; node; node = up(node)) if (node.matches(selector)) return node;
    return null;
  };
  const label = near("label");
  const button = near("button,a[href],input,select,textarea,summary,[role=button],[role=link],[role=menuitem]") ||
    (label && label.control) || target;
  const words = (node) => [node.getAttribute("aria-label"), node.innerText,
    /^(submit|button|reset|image)$/.test(node.type) ? node.value : "", node.title, node.alt,
    node.placeholder].find((text) => text && text.trim()) || "";
  const secret = (field) => field.type === "password";
  const card = (field) => /(^|\s)cc-/.test(field.autocomplete || "") ||
    /card.?(number|num|no)\b|cardnumber|\bcvv|\bcvc|\biban\b/i.test(`${field.name} ${field.id}`);
  const form = button.form || near("form");
  const fields = form ? [...form.elements] : [];
  const submits = Boolean(form) && /^(submit|image)$/.test(button.type || "");
  const text = target.isContentEditable || /^(textarea|input|select)$/i.test(target.localName);
  let top = null;
  if (hit) {
    const over = hit.nodeType === 1 ? hit : hit.parentElement;
    const inside = !over || holds(target, over) || holds(over, target) || holds(button, over) ||
      (over.closest("label") && over.closest("label").control === target);
    top = inside ? null : words(over).slice(0, 80) || over.localName;
  }
  return {
    tag: button.localName,
    kind: button.type || "",
    name: words(button).slice(0, 200),
    link: /^https?:$/.test(button.protocol || "") && !button.getAttribute("href").startsWith("#"),
    editable: text,
    rich: target.isContentEditable || target.localName === "textarea",
    disabled: Boolean(button.disabled),
    secret: secret(target),
    card: card(target),
    submits,
    form: Boolean(form),
    post: Boolean(form) && (submits && button.hasAttribute("formmethod") ? button.formMethod : form.method) === "post",
    signs_in: fields.some(secret),
    pays: fields.some(card),
    covered: top,
  };
}
