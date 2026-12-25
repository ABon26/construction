// The rules and wording of the pages. Nothing here touches the page, so Node can test it.
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

const at = (iso) => new Date(`${iso}T12:00:00Z`);
export const addDays = (iso, count) => new Date(at(iso).getTime() + count * 86400000).toISOString().slice(0, 10);
export const daysBetween = (a, b) => Math.round((at(b) - at(a)) / 86400000);
export const mondayOf = (iso) => addDays(iso, -((at(iso).getUTCDay() + 6) % 7));
export const shortDay = (iso) => `${at(iso).getUTCDate()} ${MONTHS[at(iso).getUTCMonth()]}`;
export const longDay = (iso) => `${DAYS[at(iso).getUTCDay()]} ${shortDay(iso)}`;

export function span(start, end) {
  if (!start) return "Not planned";
  if (!end || end === start) return shortDay(start);
  if (start.slice(0, 7) === end.slice(0, 7)) return `${at(start).getUTCDate()}–${shortDay(end)}`;
  return `${shortDay(start)} – ${shortDay(end)}`;
}

export const hoursText = (hours) => `${Math.round(hours * 10) / 10} h`;
export const plural = (count, word) => `${count} ${word}${count === 1 ? "" : "s"}`;
export const totalHours = (tasks) => tasks.reduce((sum, task) => sum + task.hours, 0);

// Open tasks that nothing blocks: everything they wait for is done.
// "all" holds every task: a task can wait for one of another project.
export function readyTasks(tasks, all = tasks) {
  const done = new Set(all.filter((t) => t.done).map((t) => t.id));
  return tasks.filter((t) => !t.done && t.after.every((id) => done.has(id)));
}

// The weeks a set of tasks covers (at most 53), and where each bar sits in them, in percent.
export function timeline(tasks) {
  const planned = tasks.filter((t) => t.start);
  if (!planned.length) return { weeks: [], bar: () => null };
  const first = mondayOf(planned.map((t) => t.start).sort()[0]);
  const last = planned.map((t) => t.end).sort().at(-1);
  const count = Math.min(53, Math.max(4, Math.floor(daysBetween(first, last) / 7) + 1));
  const weeks = Array.from({ length: count }, (_, i) => addDays(first, i * 7));
  const total = count * 7;
  const bar = (task) => {
    if (!task.start) return null;
    const left = Math.min(total - 1, daysBetween(first, task.start));
    const width = Math.min(total - left, daysBetween(task.start, task.end) + 1);
    return { left: (left / total) * 100, width: (width / total) * 100 };
  };
  return { weeks, bar };
}

// Rows of the flow diagram: a task sits one row below the lowest task it waits for. Within a row, tasks sit near their parents.
export function flowRows(tasks) {
  const byId = new Map(tasks.map((t) => [t.id, t]));
  const level = new Map();
  const depth = (task, seen = new Set()) => {
    if (level.has(task.id)) return level.get(task.id);
    if (seen.has(task.id)) return 0;
    seen.add(task.id);
    const parents = task.after.map((id) => byId.get(id)).filter(Boolean);
    const value = parents.length ? 1 + Math.max(...parents.map((p) => depth(p, seen))) : 0;
    level.set(task.id, value);
    return value;
  };
  const rows = [];
  for (const task of tasks) (rows[depth(task)] ||= []).push(task);
  const place = new Map();
  for (const row of rows) {
    const weight = (t) => {
      const spots = t.after.map((id) => place.get(id)).filter((v) => v !== undefined);
      return spots.length ? spots.reduce((a, b) => a + b, 0) / spots.length : 0.5;
    };
    row.sort((a, b) => weight(a) - weight(b));
    row.forEach((t, i) => place.set(t.id, (i + 0.5) / row.length));
  }
  return rows;
}

// A name in at most two short lines for a box of the diagram.
export function boxLines(name, width = 20) {
  const lines = [""];
  for (const word of name.split(" ")) {
    const line = lines.at(-1);
    if (!line) lines[lines.length - 1] = word;
    else if (line.length + word.length + 1 <= width) lines[lines.length - 1] = `${line} ${word}`;
    else lines.push(word);
  }
  const cut = (text) => (text.length > width ? `${text.slice(0, width - 1)}…` : text);
  if (lines.length > 2) return [cut(lines[0]), cut(`${lines[1].slice(0, width - 1)}…`)];
  return lines.map(cut);
}
