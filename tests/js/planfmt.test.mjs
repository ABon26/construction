import assert from "node:assert/strict";
import { test } from "node:test";
import { boxLines, flowRows, readyTasks, span, timeline } from "../../static/planfmt.js";

const task = (id, after = [], more = {}) => ({ id, after, done: false, start: null, end: null, hours: 1, ...more });

test("dates", () => {
  assert.equal(span(null, null), "Not planned");
  assert.equal(span("2027-01-09", "2027-01-10"), "9–10 Jan");
  assert.equal(span("2027-01-30", "2027-02-02"), "30 Jan – 2 Feb");
});

test("ready means everything before it is done", () => {
  const tasks = [task(1, [], { done: true }), task(2, [1]), task(3, [2])];
  assert.deepEqual(readyTasks(tasks).map((t) => t.id), [2]);
});

test("a finished task of another project does not block", () => {
  const before = task(9, [], { done: true });
  const here = [task(1, [9])];
  assert.deepEqual(readyTasks(here, [...here, before]).map((t) => t.id), [1]);
});

test("timeline keeps bars inside", () => {
  const { weeks, bar } = timeline([task(1, [], { start: "2027-01-02", end: "2027-01-02" }), task(2, [], { start: "2027-01-23", end: "2027-01-24" })]);
  assert.equal(weeks[0], "2026-12-28");
  assert.equal(weeks.length, 4);
  const last = bar({ start: "2027-01-23", end: "2027-01-24" });
  assert.ok(last.left + last.width <= 100);
});

test("flow rows sit below what they wait for", () => {
  const rows = flowRows([task(1), task(2, [1]), task(3, [1]), task(4, [2, 3]), task(5, [1, 4])]);
  assert.deepEqual(rows.map((r) => r.map((t) => t.id)), [[1], [2, 3], [4], [5]]);
});

test("box names fit", () => {
  assert.deepEqual(boxLines("Tile walls and floor"), ["Tile walls and floor"]);
  assert.ok(boxLines("A very long name that will certainly never fit in a box").every((l) => l.length <= 20));
});
