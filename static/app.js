// The construction pages. The address after # says which one: #/ (rooms), #/flow, #/room/3, #/task/7.
import { h, setChildren } from "./dom.js";
import { flowPage } from "./flow.js";
import { overviewPage, roomPage } from "./pages.js";
import { taskPage } from "./taskpage.js";

const root = document.getElementById("page");
const problem = document.getElementById("problem");

const store = {
  data: null,
  moved: null,     // {task_id, days, count} after a task with followers was moved
  draft: null,     // what is typed in the task form and not saved yet
  picking: null,   // which room or task a note is being linked to, and what was found
  get projectId() {
    let kept = 0;
    try { kept = Number(localStorage.getItem("construction.project")); } catch (e) { /* storage may be blocked */ }
    const projects = this.data.projects;
    return (projects.find((p) => p.id === (this.chosen || kept)) || projects[0])?.id;
  },
  setProject(id) {
    this.chosen = id;
    try { localStorage.setItem("construction.project", String(id)); } catch (e) { /* not kept */ }
    render();
  },
};

async function request(path, method, body) {
  let response;
  try {
    response = await fetch(path, { method, redirect: "manual", credentials: "same-origin",
      headers: body === undefined ? {} : { "Content-Type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body) });
  } catch (e) {
    throw new Error("The server cannot be reached. Check your connection and try again.");
  }
  if (response.type === "opaqueredirect" || response.status === 401) throw new Error("You have been signed out. Reload the page to sign in again.");
  let data = null;
  try { data = await response.json(); } catch (e) { /* handled below */ }
  if (!response.ok || !data) throw new Error(data?.error || `Something went wrong (error ${response.status}).`);
  return data;
}

function say(message) {
  problem.textContent = message || "";
  problem.hidden = !message;
  if (message) problem.scrollIntoView({ block: "nearest" });
}

// Every change answers with the whole state, so the page is drawn again from that. Returns the answer, or null when refused.
store.send = async (path, method = "POST", body) => {
  try {
    const data = await request(path, method, body);
    say("");
    store.data = data;
    if (data.moved) store.moved = data.moved;
    render();
    return data;
  } catch (failure) {
    say(failure.message);
    return null;
  }
};
store.get = (path) => request(path, "GET");
store.say = say;
store.render = () => render();

function render() {
  if (!store.data) return;
  const [, page, id] = location.hash.split("/");
  if (page !== "task") store.draft = null;
  const scroll = window.scrollY;
  root.dataset.page = page || "home";      // the stylesheet lays out wide screens per page
  let content;
  if (page === "room") content = roomPage(store, Number(id));
  else if (page === "task") content = taskPage(store, Number(id));
  else if (page === "flow") content = flowPage(store);
  else content = overviewPage(store);
  setChildren(root, content || [h("p", {}, "That is no longer there."), h("a", { href: "#/" }, "‹ Construction")]);
  window.scrollTo(0, scroll);
}

async function load() {
  // Do not redraw under someone who is typing.
  if (document.activeElement?.matches("input[type=text], input[type=number], input[type=date], input[type=search]")) return;
  try {
    store.data = await request("/api/state", "GET");
    say("");
    render();
  } catch (failure) {
    say(failure.message);
  }
}

window.addEventListener("hashchange", () => {
  store.picking = null;
  say("");
  render();
  window.scrollTo(0, 0);
});
document.addEventListener("visibilitychange", () => { if (!document.hidden) load(); });
load();
