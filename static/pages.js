// The overview (rooms) and the page of one room.
import { confirmButton, h } from "./dom.js";
import { hoursText, longDay, plural, readyTasks, shortDay, span, timeline, totalHours } from "./planfmt.js";
import { addRow, notesCard, renameAndRemove, warnings } from "./parts.js";

export function tabs(current) {
  return h("nav", { class: "tabs" },
    h("a", { href: "#/", "aria-current": current === "rooms" ? "page" : undefined }, "Rooms"),
    h("a", { href: "#/flow", "aria-current": current === "flow" ? "page" : undefined }, "Flow"));
}

export function projectHead(store) {
  const { data } = store;
  const choose = data.projects.length > 1 && h("select", { "aria-label": "Project", onchange: (e) => store.setProject(Number(e.target.value)) },
    data.projects.map((p) => h("option", { value: p.id, selected: p.id === store.projectId }, p.name)));
  const name = data.projects.find((p) => p.id === store.projectId)?.name;
  return [h("h1", {}, "Construction"), choose || h("p", { class: "muted" }, name)];
}

export async function newTask(store, name, roomIds = []) {
  const answer = await store.send("/api/tasks", "POST", { project_id: store.projectId, name, room_ids: roomIds });
  if (answer) location.hash = `#/task/${answer.id}`;
  return answer;
}

function calendarCard(store) {
  const url = store.data.calendar_url;
  const box = h("input", { type: "text", readOnly: true, value: url, "aria-label": "Calendar link", onfocus: (e) => e.target.select() });
  return h("details", { class: "card" }, h("summary", {}, "Proton Calendar link"),
    h("p", {}, "In Proton Calendar on the web: Settings, Calendars, Add calendar from URL. Paste this link."),
    box,
    h("div", { class: "buttons" },
      h("button", { class: "btn", type: "button", onclick: async (e) => {
        const button = e.currentTarget;
        try { await navigator.clipboard.writeText(url); button.textContent = "Copied"; } catch (x) { box.focus(); }
      } }, "Copy link"),
      confirmButton("Make a new link", "Sure? The old one stops", () => store.send("/api/calendar/new-link"))),
    h("p", { class: "muted" }, "Anyone who has this link can read the planning. Proton can take up to about 16 hours to show a change."));
}

export function overviewPage(store) {
  const { data } = store;
  const newProject = () => addRow("Name of the new project", "Add project", async (name) => {
    const answer = await store.send("/api/projects", "POST", { name });
    if (answer) store.setProject(answer.id);
    return answer;
  });
  if (!data.projects.length) return [h("h1", {}, "Construction"), h("p", {}, "Start with a project, for example “Bathroom and hallway”."), newProject()];
  const project = data.projects.find((p) => p.id === store.projectId);
  const tasks = data.tasks.filter((t) => t.project_id === project.id);
  const rooms = data.rooms.filter((r) => r.project_id === project.id);
  const ready = readyTasks(tasks, data.tasks);
  const waiting = tasks.filter((t) => !t.done).length - ready.length;
  const roomNames = (task) => task.room_ids.map((id) => rooms.find((r) => r.id === id)?.name).filter(Boolean).join(", ");
  const taskLink = (t) => h("li", {}, h("a", { href: `#/task/${t.id}` }, h("span", {}, h("strong", {}, t.done ? `✓ ${t.name}` : t.name)),
    h("small", {}, [roomNames(t), t.start ? longDay(t.start) : "Not planned", hoursText(t.hours)].filter(Boolean).join(" · "))));
  const card = (room) => {
    const own = tasks.filter((t) => t.room_ids.includes(room.id));
    const planned = own.filter((t) => t.start);
    const next = planned.find((t) => !t.done);
    return h("a", { class: "card room", href: `#/room/${room.id}` },
      h("span", { class: "split" }, h("strong", {}, room.name), h("span", { class: "muted" }, `${plural(own.length, "task")} · ${hoursText(totalHours(own))}`)),
      planned.length > 0 && h("small", {}, `${shortDay(planned[0].start)} to ${shortDay(planned.map((t) => t.end).sort().at(-1))}`),
      next && h("span", {}, `Next: ${next.name}, ${longDay(next.start)}`));
  };
  const loose = tasks.filter((t) => !t.room_ids.length);
  const shared = tasks.filter((t) => t.room_ids.length > 1).length;
  return [
    projectHead(store),
    h("p", { class: "muted" }, `${plural(tasks.length, "task")} · ${hoursText(totalHours(tasks))}`),
    tabs("rooms"),
    warnings(store, tasks),
    ready.length > 0 && h("section", { class: "card" }, h("h2", {}, "Ready to start"), h("ul", { class: "rows" }, ready.slice(0, 3).map(taskLink)),
      waiting > 0 && h("p", { class: "muted" }, `${plural(waiting, "task")} still waiting.`)),
    h("h2", {}, "Rooms"),
    rooms.map(card),
    !rooms.length && h("p", { class: "muted" }, "No rooms yet. Add the first one."),
    addRow("Name of a new room", "Add room", (name) => store.send("/api/rooms", "POST", { project_id: project.id, name })),
    shared > 0 && h("p", { class: "muted" }, `${plural(shared, "task")} belong to more than one room. Their hours count once in the total.`),
    loose.length > 0 && h("section", { class: "card" }, h("h2", {}, "Without a room"), h("ul", { class: "rows" }, loose.map(taskLink))),
    addRow("Name of a new task", "Add task", (name) => newTask(store, name)),
    calendarCard(store),
    h("details", { class: "manage" }, h("summary", {}, "New project"), newProject()),
    renameAndRemove(store, "projects", project, "project", "#/"),
  ];
}

export function roomPage(store, id) {
  const { data } = store;
  const room = data.rooms.find((r) => r.id === id);
  if (!room) return null;
  const tasks = data.tasks.filter((t) => t.room_ids.includes(id));
  const byId = new Map(data.tasks.map((t) => [t.id, t]));
  const { weeks, bar } = timeline(tasks);
  const early = new Set(data.conflicts.map((c) => c.task_id));
  const line = (task) => {
    const after = task.after.map((a) => byId.get(a)?.name).filter(Boolean);
    const also = task.room_ids.filter((r) => r !== id).map((r) => data.rooms.find((x) => x.id === r)?.name).filter(Boolean);
    const detail = [after.length && `after ${after.join(" and ")}`, also.length && `also ${also.join(", ")}`].filter(Boolean).join(" · ");
    const place = bar(task);
    let track = null;
    if (place) {
      const fill = h("span", { class: `bar${early.has(task.id) ? " early" : ""}${task.done ? " done" : ""}` });
      fill.style.left = `${place.left}%`;
      fill.style.width = `${Math.max(place.width, 2)}%`;
      track = h("span", { class: "track" }, fill);
    }
    return h("li", {}, h("a", { href: `#/task/${task.id}` },
      h("span", {}, h("strong", {}, task.done ? `✓ ${task.name}` : task.name), " ",
        h("span", { class: early.has(task.id) ? "late" : "muted" }, `${early.has(task.id) ? "⚠ " : ""}${span(task.start, task.end)} · ${hoursText(task.hours)}`)),
      detail && h("small", {}, detail), track));
  };
  // The header dates: at most four of the weeks, evenly spread.
  const step = Math.max(1, Math.ceil(weeks.length / 4));
  const scale = h("div", { class: "scale", "aria-hidden": "true" }, weeks.filter((_, i) => i % step === 0).map((w) => {
    const mark = h("span", {}, shortDay(w));
    mark.style.left = `${(weeks.indexOf(w) / weeks.length) * 100}%`;
    return mark;
  }));
  const links = data.links.filter((l) => l.room_id === id);
  const own = new Set(links.map((l) => l.note_id));
  const fromTasks = data.links.filter((l) => l.task_id && !own.has(l.note_id) && tasks.some((t) => t.id === l.task_id))
    .map((link) => ({ link, from: byId.get(link.task_id).name }));
  return [
    h("a", { class: "back", href: "#/" }, "‹ Construction"),
    h("h1", {}, room.name),
    h("p", { class: "muted" }, `${plural(tasks.length, "task")} · ${hoursText(totalHours(tasks))}`),
    warnings(store, tasks),
    h("section", { class: "card" }, weeks.length > 0 && scale,
      tasks.length ? h("ul", { class: "rows plan" }, tasks.map(line)) : h("p", { class: "muted" }, "No tasks yet.")),
    addRow("Name of a new task", "Add task", (name) => newTask(store, name, [id])),
    notesCard(store, { room_id: id }, room.name, links, fromTasks),
    renameAndRemove(store, "rooms", room, "room", "#/"),
  ];
}
