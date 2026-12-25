// The flow diagram, drawn from the links between the tasks: top to bottom.
import { h } from "./dom.js";
import { boxLines, flowRows, readyTasks, span } from "./planfmt.js";
import { warnings } from "./parts.js";
import { projectHead, tabs } from "./pages.js";

const BOX = 164;
const HIGH = 68;
const GAP = 14;
const DROP = 44;

function svg(tag, attrs, ...children) {
  const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [key, value] of Object.entries(attrs || {})) node.setAttribute(key, String(value));
  node.append(...children.flat().filter(Boolean).map((c) => (c instanceof Node ? c : document.createTextNode(c))));
  return node;
}

function diagram(tasks, all) {
  const rows = flowRows(tasks);
  const across = Math.max(2, ...rows.map((r) => r.length));
  const width = across * BOX + (across - 1) * GAP + 8;
  const height = rows.length * (HIGH + DROP) - DROP + 8;
  const spot = new Map();
  rows.forEach((row, y) => {
    const used = row.length * BOX + (row.length - 1) * GAP;
    row.forEach((task, x) => spot.set(task.id, { x: (width - used) / 2 + x * (BOX + GAP), y: 4 + y * (HIGH + DROP) }));
  });
  const ready = new Set(readyTasks(tasks, all).map((t) => t.id));
  const lines = [];
  for (const task of tasks) {
    for (const id of task.after) {
      const from = spot.get(id);
      const to = spot.get(task.id);
      if (!from || !to) continue;
      const x1 = from.x + BOX / 2;
      const y1 = from.y + HIGH;
      const x2 = to.x + BOX / 2;
      const y2 = to.y - 3;
      const mid = to.y - DROP / 2;
      lines.push(svg("path", { class: "edge", d: `M ${x1} ${y1} V ${mid} H ${x2} V ${y2}` }),
        svg("path", { class: "head", d: `M ${x2 - 5} ${y2 - 6} L ${x2} ${y2 + 2} L ${x2 + 5} ${y2 - 6} Z` }));
    }
  }
  const boxes = tasks.map((task) => {
    const { x, y } = spot.get(task.id);
    const name = boxLines(task.name);
    const kind = [task.done && "done", ready.has(task.id) && "ready", task.room_ids.length > 1 && "shared"].filter(Boolean).join(" ");
    const state = task.done ? "done" : ready.has(task.id) ? "ready" : "";
    return svg("a", { href: `#/task/${task.id}`, class: `node ${kind}` },
      svg("title", {}, task.name),
      svg("rect", { x, y, width: BOX, height: HIGH, rx: 12 }),
      name.map((line, i) => svg("text", { class: "name", x: x + BOX / 2, y: y + (name.length === 1 ? 30 : 21) + i * 17 }, line)),
      svg("text", { class: "when", x: x + BOX / 2, y: y + 58 }, [span(task.start, task.end), state].filter(Boolean).join(" · ")));
  });
  const drawing = svg("svg", { viewBox: `0 0 ${width} ${height}`, role: "group", "aria-label": "Flow diagram of the tasks" }, lines, boxes);
  // Grows with the page (to at most twice its own size, so a few boxes do not become huge); never smaller, a phone scrolls instead.
  drawing.style.width = "100%";
  drawing.style.minWidth = `${width}px`;
  drawing.style.maxWidth = `${width * 2}px`;
  return drawing;
}

// Links with a task of another project cannot be drawn here, so they are listed.
function elsewhere(data, tasks) {
  const here = new Set(tasks.map((t) => t.id));
  const project = (task) => data.projects.find((p) => p.id === task.project_id)?.name;
  const rows = data.tasks.flatMap((task) => task.after.map((id) => [task, data.tasks.find((t) => t.id === id)]))
    .filter(([task, before]) => before && here.has(task.id) !== here.has(before.id))
    .map(([task, before]) => h("li", {}, h("a", { href: `#/task/${task.id}` }, `${task.name}${here.has(task.id) ? "" : ` (${project(task)})`}`), " waits for ",
      h("a", { href: `#/task/${before.id}` }, `${before.name}${here.has(before.id) ? "" : ` (${project(before)})`}`)));
  return rows.length > 0 && h("section", { class: "card" }, h("h2", {}, "Links with other projects"), h("ul", {}, rows));
}

export function flowPage(store) {
  const { data } = store;
  if (!data.projects.length) return [h("h1", {}, "Construction"), h("a", { href: "#/" }, "Start with a project.")];
  const tasks = data.tasks.filter((t) => t.project_id === store.projectId);
  const pick = (label) => h("select", { "aria-label": label }, h("option", { value: "" }, label), tasks.map((t) => h("option", { value: t.id }, t.name)));
  const first = pick("First this task...");
  const then = pick("...then this task");
  return [
    projectHead(store),
    tabs("flow"),
    warnings(store, tasks),
    h("p", { class: "muted" }, "Top to bottom: a task can start when the ones above its arrow are finished. Tap a box to open it."),
    tasks.length ? h("div", { class: "flow" }, diagram(tasks, data.tasks)) : h("p", { class: "muted" }, "No tasks yet."),
    elsewhere(data, tasks),
    h("p", { class: "muted" }, "Blue fill = ready to start. Orange border = more than one room. Faded = done."),
    tasks.length > 1 && h("form", { class: "card", onsubmit: (e) => {
      e.preventDefault();
      if (first.value && then.value) store.send(`/api/tasks/${then.value}/links`, "POST", { after_id: Number(first.value) });
    } }, h("h2", {}, "Link two tasks"), first, then, h("button", { class: "btn primary", type: "submit" }, "Link")),
  ];
}
