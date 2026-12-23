// Pieces several pages use: the add-a-name row, the warnings, the notes card.
import { confirmButton, h } from "./dom.js";
import { span, plural } from "./planfmt.js";

// A text box with a button. onAdd gets the text; the box empties when the server took it.
export function addRow(label, button, onAdd) {
  const input = h("input", { type: "text", maxlength: 100, "aria-label": label, placeholder: label });
  const submit = async (event) => {
    event.preventDefault();
    if (input.value.trim() && (await onAdd(input.value))) input.value = "";
  };
  return h("form", { class: "add-row", onsubmit: submit }, input, h("button", { class: "btn", type: "submit" }, button));
}

export function renameAndRemove(store, kind, item, word, after) {
  const input = h("input", { type: "text", maxlength: 100, value: item.name, "aria-label": `Name of this ${word}` });
  const submit = (event) => {
    event.preventDefault();
    store.send(`/api/${kind}/${item.id}`, "PUT", { name: input.value });
  };
  return h("details", { class: "manage" }, h("summary", {}, `Rename or remove this ${word}`),
    h("form", { class: "add-row", onsubmit: submit }, input, h("button", { class: "btn", type: "submit" }, "Rename")),
    confirmButton(`Remove this ${word}`, "Sure? Press again", async () => {
      if (await store.send(`/api/${kind}/${item.id}`, "DELETE")) location.hash = after;
    }));
}

// The "move the following tasks too" question, and the tasks that are planned too early.
export function warnings(store, tasks) {
  const { data } = store;
  const byId = new Map(data.tasks.map((t) => [t.id, t]));
  const shown = new Set(tasks.map((t) => t.id));
  const out = [];
  const moved = store.moved && byId.get(store.moved.task_id);
  if (moved) {
    const days = store.moved.days;
    out.push(h("div", { class: "warn" },
      h("p", {}, h("strong", {}, `You moved ${moved.name} ${plural(Math.abs(days), "day")} ${days > 0 ? "later" : "earlier"}.`),
        ` ${plural(store.moved.count, "task")} ${store.moved.count === 1 ? "waits" : "wait"} for it.`),
      h("div", { class: "buttons" },
        h("button", { class: "btn primary", type: "button", onclick: () => {
          const { task_id, days: by } = store.moved;
          store.moved = null;
          store.send(`/api/tasks/${task_id}/move-following`, "POST", { days: by });
        } }, "Move following tasks too"),
        h("button", { class: "btn", type: "button", onclick: () => { store.moved = null; store.render(); } }, "Leave them"))));
  }
  const early = data.conflicts.filter((c) => shown.has(c.task_id) || shown.has(c.after_id));
  if (early.length) {
    out.push(h("div", { class: "warn", role: "status" }, early.map((c) => {
      const task = byId.get(c.task_id);
      const before = byId.get(c.after_id);
      return h("p", {}, "⚠ ", h("a", { href: `#/task/${task.id}` }, task.name), ` (${span(task.start, task.end)}) starts before `,
        h("a", { href: `#/task/${before.id}` }, before.name), ` (${span(before.start, before.end)}) is finished.`);
    })));
  }
  return out;
}

// target is {room_id} or {task_id}. extra: links of the tasks of a room, shown with the task's name.
export function notesCard(store, target, title, links, extra = []) {
  const { data } = store;
  const key = JSON.stringify(target);
  const open = store.picking?.key === key ? store.picking : null;
  const row = (link, from) => h("li", {},
    h("a", { href: `${data.notes_url}/#/n/${link.note_id}` }, h("span", {}, link.title), from && h("small", {}, `From task: ${from}`)),
    !from && h("button", { class: "x", type: "button", "aria-label": `Remove link to ${link.title}`,
      onclick: () => store.send(`/api/notes/link/${link.id}`, "DELETE") }, "×"));
  const list = h("ul", { class: "rows" }, links.map((l) => row(l)), extra.map(({ link, from }) => row(link, from)));
  if (!data.notes_on) {
    return h("section", { class: "card" }, h("h2", {}, "Notes"), list, h("p", { class: "muted" }, "The connection with the Notes app is not set up yet."));
  }
  const find = async (query) => {
    try {
      const found = await store.get(`/api/notes/search?q=${encodeURIComponent(query)}`);
      store.picking = { key, mode: "link", query, found: found.notes };
      store.say("");
    } catch (failure) {
      store.say(failure.message);
    }
    store.render();
  };
  let picker = null;
  if (open?.mode === "link") {
    const input = h("input", { type: "search", value: open.query, "aria-label": "Search your private notes", placeholder: "Search your private notes" });
    picker = h("div", { class: "picker" },
      h("form", { class: "add-row", onsubmit: (e) => { e.preventDefault(); find(input.value); } }, input, h("button", { class: "btn", type: "submit" }, "Search")),
      h("ul", { class: "rows" }, open.found.map((note) => h("li", {}, h("button", { class: "pick", type: "button",
        onclick: () => { store.picking = null; store.send("/api/notes/link", "POST", { ...target, note_id: note.id }); } }, note.title)))),
      !open.found.length && h("p", { class: "muted" }, "No private note found."));
  } else if (open?.mode === "new") {
    const input = h("input", { type: "text", maxlength: 100, value: title, "aria-label": "Title of the new note" });
    picker = h("form", { class: "add-row", onsubmit: (e) => {
      e.preventDefault();
      store.picking = null;
      store.send("/api/notes/new", "POST", { ...target, title: input.value });
    } }, input, h("button", { class: "btn primary", type: "submit" }, "Create"));
  }
  return h("section", { class: "card" }, h("h2", {}, "Notes"), list,
    h("div", { class: "buttons" },
      h("button", { class: "btn", type: "button", onclick: () => find("") }, "+ Link a note"),
      h("button", { class: "btn", type: "button", onclick: () => { store.picking = { key, mode: "new" }; store.render(); } }, "New note")),
    picker);
}
