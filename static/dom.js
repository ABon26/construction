// Small helpers for building the page. Everything from the server goes onto the page as text, never as markup.

const PROPERTIES = new Set(["value", "checked", "disabled", "hidden", "selected", "required", "readOnly"]);

// h("button", { class: "btn", onclick: save }, "Save")  makes <button class="btn">Save</button> with a click handler.
export function h(tag, attrs, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(attrs || {})) {
    if (value === undefined || value === null || value === false) continue;
    if (key === "style") throw new Error("Use a CSS class: the Content-Security-Policy does not allow style attributes.");
    if (key === "class") node.className = value;
    else if (key.startsWith("on") && typeof value === "function") node.addEventListener(key.slice(2), value);
    else if (PROPERTIES.has(key)) node[key] = value;
    else node.setAttribute(key, value === true ? "" : String(value));
  }
  for (const child of children.flat(Infinity)) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return node;
}

// Replaces what is inside a node. Empty parts (null, undefined, false) are skipped: replaceChildren(null) would write the word "null".
export function setChildren(node, ...children) {
  node.replaceChildren(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false));
}

// A button that asks twice before it does something that cannot be undone: the first click changes its text.
export function confirmButton(label, sure, onConfirm) {
  let timer = null;
  const button = h("button", { type: "button", class: "btn danger" }, label);
  const reset = () => {
    clearTimeout(timer);
    timer = null;
    button.textContent = label;
  };
  button.addEventListener("click", () => {
    if (timer === null) {
      button.textContent = sure;
      timer = setTimeout(reset, 4000);
    } else {
      reset();
      onConfirm();
    }
  });
  return button;
}
