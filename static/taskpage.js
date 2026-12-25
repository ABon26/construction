// One task: when, how long, which rooms, what it waits for, what to buy or hire, and its notes.
import { confirmButton, h } from "./dom.js";
import { longDay, shortDay } from "./planfmt.js";
import { notesCard, warnings } from "./parts.js";

function draftOf(task) {
  return { id: task.id, project_id: task.project_id, name: task.name, start: task.start || "", end: task.end || "", hours: task.hours ? String(task.hours) : "",
    room_ids: [...task.room_ids], show_on_tasks: task.show_on_tasks, done: task.done };
}

function form(store, task) {
  if (store.draft?.id !== task.id) store.draft = { ...draftOf(task), was: draftOf(task) };
  const draft = store.draft;
  const { projects } = store.data;
  const rooms = store.data.rooms.filter((r) => r.project_id === draft.project_id);
  const move = (project) => {
    draft.project_id = project;
    draft.room_ids = project === task.project_id ? [...task.room_ids] : [];
    store.render();
  };
  const field = (label, type, key, more = {}) => h("label", { class: "field" }, h("span", {}, label),
    h("input", { type, value: draft[key], ...more, oninput: (e) => { draft[key] = e.target.value; } }));
  const tick = (label, checked, onchange) => h("label", { class: "tick" }, h("input", { type: "checkbox", checked, onchange }), h("span", {}, label));
  const save = async (event) => {
    event.preventDefault();
    // Only what was changed here is sent, so a tick made elsewhere meanwhile is not undone. A new start alone keeps the length.
    const { was } = draft;
    const body = {};
    for (const key of ["name", "show_on_tasks", "done"]) if (draft[key] !== was[key]) body[key] = draft[key];
    const moved = draft.project_id !== was.project_id;
    if (moved) body.project_id = draft.project_id;
    if (moved || String(draft.room_ids) !== String(was.room_ids)) body.room_ids = draft.room_ids;
    if (draft.hours !== was.hours) body.hours = Number(draft.hours.replace(",", ".") || 0);
    for (const key of ["start", "end"]) if (draft[key] !== was[key]) body[key] = draft[key] || null;
    if (body.start === null) body.end = null;
    if (Number.isNaN(body.hours)) return store.say("Hours must be a number from 0 to 1000.");
    store.draft = null;
    store.moved = null;
    if (!(await store.send(`/api/tasks/${task.id}`, "PUT", body))) store.draft = draft;
    else if (moved) store.setProject(draft.project_id);      // "‹ Construction" then leads to where the task went
  };
  return h("form", { class: "card", onsubmit: save },
    field("Task", "text", "name", { maxlength: 100 }),
    h("div", { class: "fields" }, field("Start", "date", "start"), field("End", "date", "end"), field("Hours", "text", "hours", { inputmode: "decimal" })),
    projects.length > 1 && h("label", { class: "field" }, h("span", {}, "Project"),
      h("select", { onchange: (e) => move(Number(e.target.value)) }, projects.map((p) => h("option", { value: p.id, selected: p.id === draft.project_id }, p.name)))),
    !rooms.length && h("p", { class: "muted" }, "This project has no rooms yet. Add one on the start page."),
    rooms.length > 0 && h("fieldset", {}, h("legend", {}, "Rooms"), rooms.map((room) => tick(room.name, draft.room_ids.includes(room.id), (e) => {
      draft.room_ids = e.target.checked ? [...draft.room_ids, room.id] : draft.room_ids.filter((r) => r !== room.id);
    }))),
    tick("Also show on my Tasks page", draft.show_on_tasks, (e) => { draft.show_on_tasks = e.target.checked; }),
    tick("Done", draft.done, (e) => { draft.done = e.target.checked; }),
    h("button", { class: "btn primary", type: "submit" }, "Save"));
}

function linksCard(store, task) {
  const { data } = store;
  const others = data.tasks.filter((t) => t.id !== task.id);
  const same = others.filter((t) => t.project_id === task.project_id);     // new links stay within one project
  const before = others.filter((t) => task.after.includes(t.id));          // a moved task keeps links with other projects
  const behind = others.filter((t) => t.after.includes(task.id));
  const where = (other) => (other.project_id === task.project_id ? "" : ` (${data.projects.find((p) => p.id === other.project_id)?.name})`);
  const row = (other, taskId, afterId) => h("li", {},
    h("a", { href: `#/task/${other.id}` }, h("span", {}, other.name, where(other), other.start ? ` · ${shortDay(other.start)}` : "")),
    h("button", { class: "x", type: "button", "aria-label": `Remove link to ${other.name}`,
      onclick: () => store.send(`/api/tasks/${taskId}/links/${afterId}`, "DELETE") }, "×"));
  const add = (label, options, link) => options.length > 0 && h("select", { "aria-label": label, onchange: (e) => {
    const other = Number(e.target.value);
    if (other) link(other);
  } }, h("option", { value: "" }, label), options.map((t) => h("option", { value: t.id }, t.name)));
  return h("section", { class: "card" }, h("h2", {}, "Linked tasks"),
    h("h3", {}, "Waits for"), h("ul", { class: "rows" }, before.map((t) => row(t, task.id, t.id))),
    add("+ This task waits for...", same.filter((t) => !task.after.includes(t.id)),
      (other) => store.send(`/api/tasks/${task.id}/links`, "POST", { after_id: other })),
    h("h3", {}, "Then comes"), h("ul", { class: "rows" }, behind.map((t) => row(t, t.id, task.id))),
    add("+ After this task comes...", same.filter((t) => !t.after.includes(task.id)),
      (other) => store.send(`/api/tasks/${other}/links`, "POST", { after_id: task.id })),
    !same.length && !before.length && !behind.length && h("p", { class: "muted" }, "Add a second task to link them."));
}

function itemsCard(store, task) {
  const { data } = store;
  const own = data.items.filter((i) => i.task_id === task.id);
  const put = (item, body) => store.send(`/api/items/${item.id}`, "PUT", body);
  const remove = (item) => h("button", { class: "x", type: "button", "aria-label": `Remove ${item.name}`,
    onclick: () => store.send(`/api/items/${item.id}`, "DELETE") }, "×");
  const tick = (label, checked, key, item) => h("label", { class: "tick" },
    h("input", { type: "checkbox", checked, onchange: (e) => put(item, { [key]: e.target.checked }) }), h("span", {}, label));
  const date = (label, item, key, value) => h("label", { class: "field" }, h("span", {}, label),
    h("input", { type: "date", value: value || "", onchange: (e) => put(item, { [key]: e.target.value || null }) }));
  const buy = own.filter((i) => i.kind === "buy");
  const hire = own.filter((i) => i.kind === "hire");
  const hired = (item) => {
    const shared = data.shared_hires.find((s) => s.ids.includes(item.id));
    return h("li", { class: "hire" },
      h("div", { class: "split" }, h("strong", {}, item.name), remove(item)),
      h("div", { class: "fields two" }, date("Pick up", item, "pick_up", item.needed), date("Return", item, "return_day", item.back)),
      tick("Picked up", item.got, "got", item),
      tick("Returned", item.returned, "returned", item),
      shared && h("p", { class: "muted" }, `Listed once on your Tasks page, for ${shared.tasks.join(" and ")}.`));
  };
  const kind = h("select", { "aria-label": "Buy or hire" }, h("option", { value: "buy" }, "Buy"), h("option", { value: "hire" }, "Hire"));
  const name = h("input", { type: "text", maxlength: 100, "aria-label": "Tool or material", placeholder: "Tool or material" });
  return h("section", { class: "card" }, h("h2", {}, "Buy"),
    h("ul", { class: "rows" }, buy.map((item) => h("li", {}, tick(item.name, item.got, "got", item), remove(item)))),
    !buy.length && h("p", { class: "muted" }, "Nothing to buy."),
    h("h2", {}, "Hire"),
    h("ul", { class: "rows" }, hire.map(hired)),
    !hire.length && h("p", { class: "muted" }, "Nothing to hire."),
    !task.start && own.length > 0 && h("p", { class: "muted" }, "Give the task a start date: that is the day these are needed."),
    task.start && buy.some((i) => !i.got) && h("p", { class: "muted" }, `On your Tasks page for ${longDay(task.start)}.`),
    h("form", { class: "add-row", onsubmit: (e) => {
      e.preventDefault();
      if (name.value.trim()) store.send("/api/items", "POST", { task_id: task.id, kind: kind.value, name: name.value });
    } }, kind, name, h("button", { class: "btn", type: "submit" }, "Add")));
}

export function taskPage(store, id) {
  const { data } = store;
  const task = data.tasks.find((t) => t.id === id);
  if (!task) return null;
  const home = data.rooms.find((r) => task.room_ids.includes(r.id));
  return [
    h("a", { class: "back", href: home ? `#/room/${home.id}` : "#/" }, `‹ ${home ? home.name : "Construction"}`),
    h("h1", {}, task.name),
    warnings(store, [task]),
    form(store, task),
    linksCard(store, task),
    itemsCard(store, task),
    notesCard(store, { task_id: id }, task.name, data.links.filter((l) => l.task_id === id)),
    h("div", { class: "manage" }, confirmButton("Remove this task", "Sure? Press again", async () => {
      if (await store.send(`/api/tasks/${id}`, "DELETE")) location.hash = home ? `#/room/${home.id}` : "#/";
    })),
  ];
}
