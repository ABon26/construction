//! The rules: projects, rooms, tasks, the links between tasks, and what to buy or hire.
use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Duration, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use crate::error::{bad, Failure, Res};

pub type Data = Map<String, Value>;

const MAX_NAME: usize = 100;
const MAX_HOURS: f64 = 1000.0;
const MAX_TASKS: i64 = 500;

pub fn today() -> NaiveDate {
    chrono::Utc::now().with_timezone(&chrono_tz::Europe::Amsterdam).date_naive()
}

pub fn iso(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

pub fn parse_day(text: &str) -> Option<NaiveDate> {
    if text.len() != 10 {
        return None;
    }
    let day = NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    use chrono::Datelike;
    (2000..=2100).contains(&day.year()).then_some(day)
}

/// One line of text, spaces tidied, 1 to 100 characters.
pub fn name_of(value: Option<&Value>) -> Res<String> {
    let Some(text) = value.and_then(Value::as_str) else { return bad("Type a name.") };
    let text: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return bad("Type a name.");
    }
    if text.chars().count() > MAX_NAME {
        return bad("That name is too long (at most 100 characters).");
    }
    Ok(text)
}

fn day_of(value: &Value) -> Res<Option<NaiveDate>> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.is_empty() => Ok(None),
        Value::String(s) => match parse_day(s) {
            Some(day) => Ok(Some(day)),
            None => bad("That date was not understood."),
        },
        _ => bad("That date was not understood."),
    }
}

pub fn id_of(value: Option<&Value>) -> Res<i64> {
    match value.and_then(Value::as_i64) {
        Some(id) if id > 0 => Ok(id),
        _ => bad("The request was not understood."),
    }
}

fn exists(conn: &Connection, table: &str, id: i64) -> Res<()> {
    let found = conn.query_row(&format!("SELECT 1 FROM {table} WHERE id = ?"), [id], |_| Ok(())).optional()?;
    found.ok_or(Failure::NotFound)
}

// --- projects and rooms ----------------------------------------------------------------------
pub fn add_project(conn: &Connection, data: &Data) -> Res<i64> {
    conn.execute("INSERT INTO projects (name) VALUES (?)", [name_of(data.get("name"))?])?;
    Ok(conn.last_insert_rowid())
}

pub fn add_room(conn: &Connection, data: &Data) -> Res<i64> {
    let project = id_of(data.get("project_id"))?;
    exists(conn, "projects", project)?;
    conn.execute("INSERT INTO rooms (project_id, name) VALUES (?, ?)", params![project, name_of(data.get("name"))?])?;
    Ok(conn.last_insert_rowid())
}

pub fn rename(conn: &Connection, table: &str, id: i64, data: &Data) -> Res<()> {
    exists(conn, table, id)?;
    conn.execute(&format!("UPDATE {table} SET name = ? WHERE id = ?"), params![name_of(data.get("name"))?, id])?;
    Ok(())
}

pub fn remove(conn: &Connection, table: &str, id: i64) -> Res<()> {
    exists(conn, table, id)?;
    conn.execute(&format!("DELETE FROM {table} WHERE id = ?"), [id])?;
    Ok(())
}

// --- tasks -----------------------------------------------------------------------------------
#[derive(Clone, Debug)]
pub struct Task {
    pub id: i64,
    pub project_id: i64,
    pub name: String,
    pub start: Option<NaiveDate>,
    pub end: Option<NaiveDate>,
    pub hours: f64,
    pub done_on: Option<String>,
    pub show_on_tasks: bool,
    pub rooms: Vec<i64>,
    pub after: Vec<i64>,
}

pub fn tasks(conn: &Connection) -> Res<Vec<Task>> {
    let mut rooms: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut st = conn.prepare("SELECT task_id, room_id FROM task_rooms ORDER BY room_id")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)))? {
        let (task, room) = row?;
        rooms.entry(task).or_default().push(room);
    }
    let mut after: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut st = conn.prepare("SELECT task_id, after_id FROM deps ORDER BY after_id")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)))? {
        let (task, before) = row?;
        after.entry(task).or_default().push(before);
    }
    let mut st = conn.prepare(
        "SELECT id, project_id, name, start_day, end_day, hours, done_on, show_on_tasks FROM tasks
         ORDER BY start_day IS NULL, start_day, end_day, id",
    )?;
    let list = st
        .query_map([], |r| {
            let day = |text: Option<String>| text.as_deref().and_then(parse_day);
            Ok(Task {
                id: r.get(0)?,
                project_id: r.get(1)?,
                name: r.get(2)?,
                start: day(r.get(3)?),
                end: day(r.get(4)?),
                hours: r.get(5)?,
                done_on: r.get(6)?,
                show_on_tasks: r.get(7)?,
                rooms: Vec::new(),
                after: Vec::new(),
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list
        .into_iter()
        .map(|mut t| {
            t.rooms = rooms.remove(&t.id).unwrap_or_default();
            t.after = after.remove(&t.id).unwrap_or_default();
            t
        })
        .collect())
}

fn task(conn: &Connection, id: i64) -> Res<Task> {
    tasks(conn)?.into_iter().find(|t| t.id == id).ok_or(Failure::NotFound)
}

/// Writes the fields that are given; the others stay. Returns how many days the task's end moved (0 = not moved).
fn write_task(conn: &Connection, id: i64, data: &Data) -> Res<i64> {
    let old = task(conn, id)?;
    let name = match data.get("name") {
        Some(v) => name_of(Some(v))?,
        None => old.name.clone(),
    };
    let start = match data.get("start") {
        Some(v) => day_of(v)?,
        None => old.start,
    };
    let mut end = match data.get("end") {
        Some(v) => day_of(v)?,
        None => old.end,
    };
    // A new start without a new end keeps the length of the task.
    if data.contains_key("start") && !data.contains_key("end") {
        if let (Some(new), Some(from), Some(to)) = (start, old.start, old.end) {
            end = Some(new + (to - from));
        }
    }
    let (start, end) = match (start, end) {
        (Some(s), Some(e)) if e < s => return bad("The end date is before the start date."),
        (Some(s), e) => (Some(s), Some(e.unwrap_or(s))),
        (None, Some(e)) => (Some(e), Some(e)),
        (None, None) => (None, None),
    };
    let hours = match data.get("hours") {
        None => old.hours,
        Some(Value::Null) => 0.0,
        Some(v) => match v.as_f64() {
            Some(h) if (0.0..=MAX_HOURS).contains(&h) => h,
            _ => return bad("Hours must be a number from 0 to 1000."),
        },
    };
    let done_on = match data.get("done") {
        None => old.done_on.clone(),
        Some(Value::Bool(true)) => Some(old.done_on.clone().unwrap_or_else(|| iso(today()))),
        Some(Value::Bool(false)) => None,
        _ => return bad("The request was not understood."),
    };
    let show = match data.get("show_on_tasks") {
        None => old.show_on_tasks,
        Some(Value::Bool(b)) => *b,
        _ => return bad("The request was not understood."),
    };
    conn.execute(
        "UPDATE tasks SET name = ?, start_day = ?, end_day = ?, hours = ?, done_on = ?, show_on_tasks = ? WHERE id = ?",
        params![name, start.map(iso), end.map(iso), hours, done_on, show, id],
    )?;
    // Moving to another project takes only this task: its rooms belong to the old project and are dropped, its links stay.
    let project = match data.get("project_id") {
        None => old.project_id,
        Some(v) => id_of(Some(v))?,
    };
    if project != old.project_id {
        exists(conn, "projects", project)?;
        conn.execute("UPDATE tasks SET project_id = ? WHERE id = ?", [project, id])?;
        conn.execute("DELETE FROM task_rooms WHERE task_id = ?", [id])?;
    }
    if let Some(value) = data.get("room_ids") {
        let Some(list) = value.as_array() else { return bad("The request was not understood.") };
        conn.execute("DELETE FROM task_rooms WHERE task_id = ?", [id])?;
        for entry in list {
            let room = id_of(Some(entry))?;
            let ok = conn.query_row("SELECT 1 FROM rooms WHERE id = ? AND project_id = ?", [room, project], |_| Ok(())).optional()?;
            if ok.is_none() {
                return bad("That room is not part of this project.");
            }
            conn.execute("INSERT OR IGNORE INTO task_rooms (task_id, room_id) VALUES (?, ?)", [id, room])?;
        }
    }
    Ok(match (old.end, end) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 0,
    })
}

pub fn add_task(conn: &Connection, data: &Data) -> Res<i64> {
    let project = id_of(data.get("project_id"))?;
    exists(conn, "projects", project)?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM tasks", [], |r| r.get(0))?;
    if count >= MAX_TASKS {
        return bad("There are already 500 tasks. Remove some first.");
    }
    conn.execute("INSERT INTO tasks (project_id, name) VALUES (?, ?)", params![project, name_of(data.get("name"))?])?;
    let id = conn.last_insert_rowid();
    write_task(conn, id, data)?;
    Ok(id)
}

/// Every task that comes after this one, directly or through others.
pub fn followers(all: &[Task], id: i64) -> Vec<i64> {
    let mut found: HashSet<i64> = HashSet::new();
    let mut queue = vec![id];
    while let Some(current) = queue.pop() {
        for t in all.iter().filter(|t| t.after.contains(&current)) {
            if t.id != id && found.insert(t.id) {
                queue.push(t.id);
            }
        }
    }
    all.iter().filter(|t| found.contains(&t.id)).map(|t| t.id).collect()
}

/// The open, planned tasks behind this one: the ones "move the following tasks too" would move.
fn movable(all: &[Task], id: i64) -> Vec<i64> {
    let behind: HashSet<i64> = followers(all, id).into_iter().collect();
    all.iter().filter(|t| behind.contains(&t.id) && t.done_on.is_none() && t.start.is_some()).map(|t| t.id).collect()
}

/// Changes a task. When its dates moved and other tasks wait for it, the answer says so, so the page can offer to move them.
pub fn change_task(conn: &Connection, id: i64, data: &Data) -> Res<Option<Value>> {
    let days = write_task(conn, id, data)?;
    if days == 0 {
        return Ok(None);
    }
    let count = movable(&tasks(conn)?, id).len();
    Ok((count > 0).then(|| json!({"task_id": id, "days": days, "count": count})))
}

pub fn move_following(conn: &Connection, id: i64, data: &Data) -> Res<()> {
    let Some(days) = data.get("days").and_then(Value::as_i64).filter(|d| *d != 0 && d.abs() <= 3660) else {
        return bad("The request was not understood.");
    };
    let all = tasks(conn)?;
    if !all.iter().any(|t| t.id == id) {
        return Err(Failure::NotFound);
    }
    let by = Duration::days(days);
    let moving: HashSet<i64> = movable(&all, id).into_iter().collect();
    for t in all.iter().filter(|t| moving.contains(&t.id)) {
        conn.execute(
            "UPDATE tasks SET start_day = ?, end_day = ? WHERE id = ?",
            params![t.start.map(|d| iso(d + by)), t.end.map(|d| iso(d + by)), t.id],
        )?;
        // Hire dates that were typed by hand move along; empty ones follow the task anyway.
        let mut st = conn.prepare("SELECT id, pick_up, return_day FROM items WHERE task_id = ? AND got_on IS NULL")?;
        let typed = st
            .query_map([t.id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (item, pick_up, back) in typed {
            let shift = |d: Option<String>| d.as_deref().and_then(parse_day).map(|d| iso(d + by));
            conn.execute("UPDATE items SET pick_up = ?, return_day = ? WHERE id = ?", params![shift(pick_up), shift(back), item])?;
        }
    }
    Ok(())
}

pub fn add_link(conn: &Connection, id: i64, data: &Data) -> Res<()> {
    let after = id_of(data.get("after_id"))?;
    let all = tasks(conn)?;
    let find = |id: i64| all.iter().find(|t| t.id == id).ok_or(Failure::NotFound);
    if find(id)?.project_id != find(after)?.project_id {
        return bad("Only tasks of the same project can be linked.");
    }
    if id == after || followers(&all, id).contains(&after) {
        return bad("That would make a circle: the two tasks would wait for each other.");
    }
    conn.execute("INSERT OR IGNORE INTO deps (task_id, after_id) VALUES (?, ?)", [id, after])?;
    Ok(())
}

pub fn remove_link(conn: &Connection, id: i64, after: i64) -> Res<()> {
    conn.execute("DELETE FROM deps WHERE task_id = ? AND after_id = ?", [id, after])?;
    Ok(())
}

/// Planned too early: an open task that starts before a task it waits for is finished (the same day is fine).
pub fn conflicts(all: &[Task]) -> Vec<(i64, i64)> {
    let by_id: HashMap<i64, &Task> = all.iter().map(|t| (t.id, t)).collect();
    let mut out = Vec::new();
    for t in all.iter().filter(|t| t.done_on.is_none()) {
        for before in t.after.iter().filter_map(|id| by_id.get(id)) {
            if before.done_on.is_none() && matches!((t.start, before.end), (Some(s), Some(e)) if s < e) {
                out.push((t.id, before.id));
            }
        }
    }
    out
}

// --- buy and hire ----------------------------------------------------------------------------
#[derive(Clone, Debug)]
pub struct Item {
    pub id: i64,
    pub task_id: i64,
    pub kind: String,
    pub name: String,
    pub pick_up: Option<NaiveDate>,
    pub return_day: Option<NaiveDate>,
    pub got_on: Option<String>,
    pub returned_on: Option<String>,
}

pub fn items(conn: &Connection) -> Res<Vec<Item>> {
    let mut st = conn.prepare("SELECT id, task_id, kind, name, pick_up, return_day, got_on, returned_on FROM items ORDER BY id")?;
    let list = st
        .query_map([], |r| {
            let day = |text: Option<String>| text.as_deref().and_then(parse_day);
            Ok(Item {
                id: r.get(0)?,
                task_id: r.get(1)?,
                kind: r.get(2)?,
                name: r.get(3)?,
                pick_up: day(r.get(4)?),
                return_day: day(r.get(5)?),
                got_on: r.get(6)?,
                returned_on: r.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list)
}

/// The day something is needed (bought or picked up) and the day a hired thing goes back. Without typed dates they follow the task.
pub fn item_days(item: &Item, task: &Task) -> (Option<NaiveDate>, Option<NaiveDate>) {
    if item.kind != "hire" {
        return (task.start, None);
    }
    let pick_up = item.pick_up.or(task.start);
    let back = item.return_day.or_else(|| task.end.map(|d| d + Duration::days(1)));
    (pick_up, back.map(|b| pick_up.map_or(b, |p| b.max(p))))
}

pub fn add_item(conn: &Connection, data: &Data) -> Res<i64> {
    let task_id = id_of(data.get("task_id"))?;
    exists(conn, "tasks", task_id)?;
    let kind = match data.get("kind").and_then(Value::as_str) {
        Some(k @ ("buy" | "hire")) => k,
        _ => return bad("Choose Buy or Hire."),
    };
    conn.execute("INSERT INTO items (task_id, kind, name) VALUES (?, ?, ?)", params![task_id, kind, name_of(data.get("name"))?])?;
    let id = conn.last_insert_rowid();
    change_item(conn, id, data)?;
    Ok(id)
}

pub fn change_item(conn: &Connection, id: i64, data: &Data) -> Res<()> {
    let old = items(conn)?.into_iter().find(|i| i.id == id).ok_or(Failure::NotFound)?;
    let name = match data.get("name") {
        Some(v) => name_of(Some(v))?,
        None => old.name,
    };
    let pick_up = match data.get("pick_up") {
        Some(v) => day_of(v)?,
        None => old.pick_up,
    };
    let back = match data.get("return_day") {
        Some(v) => day_of(v)?,
        None => old.return_day,
    };
    if matches!((pick_up, back), (Some(p), Some(b)) if b < p) {
        return bad("The return date is before the pick-up date.");
    }
    conn.execute("UPDATE items SET name = ?, pick_up = ?, return_day = ? WHERE id = ?", params![name, pick_up.map(iso), back.map(iso), id])?;
    for (field, column) in [("got", "got_on"), ("returned", "returned_on")] {
        match data.get(field) {
            None => {}
            Some(Value::Bool(done)) => tick_item(conn, id, column, *done)?,
            _ => return bad("The request was not understood."),
        }
    }
    Ok(())
}

fn tick_item(conn: &Connection, id: i64, column: &str, done: bool) -> Res<()> {
    if done {
        conn.execute(&format!("UPDATE items SET {column} = COALESCE({column}, ?) WHERE id = ?"), params![iso(today()), id])?;
    } else {
        conn.execute(&format!("UPDATE items SET {column} = NULL WHERE id = ?"), [id])?;
    }
    Ok(())
}

/// One hired machine as it is listed: the same name, needed for tasks of one project in periods that overlap or follow each other.
pub struct Hire {
    pub ids: Vec<i64>,
    pub name: String,
    pub tasks: Vec<String>,
    pub pick_up: Option<NaiveDate>,
    pub back: Option<NaiveDate>,
    pub got_on: Option<String>,
    pub returned_on: Option<String>,
}

pub fn hires(all: &[Task], list: &[Item]) -> Vec<Hire> {
    type Key = (i64, String, bool, bool, bool);
    type Entry<'a> = (Option<NaiveDate>, Option<NaiveDate>, &'a Item, &'a Task);
    let by_id: HashMap<i64, &Task> = all.iter().map(|t| (t.id, t)).collect();
    let mut groups: BTreeMap<Key, Vec<Entry>> = BTreeMap::new();
    for item in list.iter().filter(|i| i.kind == "hire") {
        let Some(task) = by_id.get(&item.task_id) else { continue };
        let (from, to) = item_days(item, task);
        let key = (task.project_id, item.name.to_lowercase(), from.is_some(), item.got_on.is_some(), item.returned_on.is_some());
        groups.entry(key).or_default().push((from, to, item, task));
    }
    let mut out: Vec<Hire> = Vec::new();
    for mut group in groups.into_values() {
        group.sort_by_key(|e| (e.0, e.2.id));
        let first = out.len();
        for (from, to, item, task) in group {
            let joins = out.len() > first
                && match (out.last().and_then(|h| h.back), from) {
                    (Some(back), Some(from)) => from <= back + Duration::days(1),
                    (_, None) => true,
                    _ => false,
                };
            if joins {
                let last = out.last_mut().expect("a hire");
                last.ids.push(item.id);
                last.back = last.back.max(to);
                if !last.tasks.contains(&task.name) {
                    last.tasks.push(task.name.clone());
                }
            } else {
                out.push(Hire {
                    ids: vec![item.id],
                    name: item.name.clone(),
                    tasks: vec![task.name.clone()],
                    pick_up: from,
                    back: to,
                    got_on: item.got_on.clone(),
                    returned_on: item.returned_on.clone(),
                });
            }
        }
    }
    out
}

// --- the dashboard's Tasks page --------------------------------------------------------------
/// What belongs on the Tasks page: things to buy, to pick up and to bring back, and the tasks marked "show". A row stays while
/// something in it is open, and until the end of the day it was ticked (so a wrong tick can be undone).
pub fn todo_rows(conn: &Connection, today: NaiveDate) -> Res<Vec<Value>> {
    let all = tasks(conn)?;
    let list = items(conn)?;
    let day = iso(today);
    let open_or_today = |on: &Option<String>| on.as_deref().is_none_or(|d| d == day);
    let mut rows: Vec<(Option<NaiveDate>, Value)> = Vec::new();
    let mut add = |due: Option<NaiveDate>, title: String, note: String, entries: Vec<Value>| {
        rows.push((due, json!({"title": title, "due": due.map(iso), "note": note, "entries": entries})));
    };
    let shared = hires(&all, &list);
    let owner = |h: &Hire| list.iter().find(|i| Some(&i.id) == h.ids.first()).map(|i| i.task_id);
    let ids_of = |h: &Hire| h.ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    for t in &all {
        // What is needed for this task: the things to buy, and the machines it is the first to use. (due, entry, stays visible)
        let mut needed: Vec<(Option<NaiveDate>, Value, bool)> = list
            .iter()
            .filter(|i| i.task_id == t.id && i.kind == "buy")
            .map(|i| (t.start, json!({"ref": format!("got:{}", i.id), "name": i.name, "done": i.got_on.is_some()}), open_or_today(&i.got_on)))
            .collect();
        let buys = !needed.is_empty();
        for h in shared.iter().filter(|h| owner(h) == Some(t.id) && h.returned_on.is_none()) {
            let entry = json!({"ref": format!("got:{}", ids_of(h)), "name": format!("Hire: {}", h.name), "done": h.got_on.is_some()});
            needed.push((h.pick_up, entry, open_or_today(&h.got_on)));
        }
        if needed.iter().any(|n| n.2) {
            let due = needed.iter().filter(|n| n.2).filter_map(|n| n.0).min();
            let word = if buys { "Buy for" } else { "Hire for" };
            add(due, format!("{word}: {}", t.name), String::new(), needed.into_iter().map(|n| n.1).collect());
        }
        if t.show_on_tasks && open_or_today(&t.done_on) {
            let entries = vec![json!({"ref": format!("task:{}", t.id), "name": "Done", "done": t.done_on.is_some()})];
            add(t.start, t.name.clone(), "Construction task".into(), entries);
        }
    }
    for h in shared.iter().filter(|h| open_or_today(&h.returned_on)) {
        let entries = vec![json!({"ref": format!("returned:{}", ids_of(h)), "name": "Returned", "done": h.returned_on.is_some()})];
        add(h.back, format!("Return: {}", h.name), format!("For {}", h.tasks.join(", ")), entries);
    }
    rows.sort_by_key(|row| (row.0.is_none(), row.0));
    Ok(rows.into_iter().map(|row| row.1).collect())
}

pub fn tick(conn: &Connection, data: &Data) -> Res<()> {
    let (Some(reference), Some(done)) = (data.get("ref").and_then(Value::as_str), data.get("done").and_then(Value::as_bool)) else {
        return bad("The request was not understood.");
    };
    let Some((kind, ids)) = reference.split_once(':') else { return bad("The request was not understood.") };
    for text in ids.split(',').take(100) {
        let Ok(id) = text.parse::<i64>() else { return bad("The request was not understood.") };
        match kind {
            "got" | "returned" => {
                exists(conn, "items", id)?;
                tick_item(conn, id, if kind == "got" { "got_on" } else { "returned_on" }, done)?;
            }
            "task" => {
                let mut data = Data::new();
                data.insert("done".into(), json!(done));
                write_task(conn, id, &data)?;
            }
            _ => return bad("The request was not understood."),
        }
    }
    Ok(())
}

// --- the calendar ----------------------------------------------------------------------------
pub struct Entry {
    pub uid: String,
    pub title: String,
    pub from: NaiveDate,
    /// The last day (included).
    pub to: NaiveDate,
    pub details: String,
}

pub fn calendar(conn: &Connection) -> Res<Vec<Entry>> {
    let all = tasks(conn)?;
    let mut names: HashMap<i64, String> = HashMap::new();
    let mut st = conn.prepare("SELECT id, name FROM rooms")?;
    for row in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))? {
        let (id, name) = row?;
        names.insert(id, name);
    }
    let mut out = Vec::new();
    for t in &all {
        let (Some(from), Some(to)) = (t.start, t.end) else { continue };
        let rooms: Vec<&str> = t.rooms.iter().filter_map(|id| names.get(id)).map(String::as_str).collect();
        let hours = if t.hours > 0.0 { format!(" ({} h)", t.hours) } else { String::new() };
        let done = if t.done_on.is_some() { "✓ " } else { "" };
        out.push(Entry { uid: format!("task-{}", t.id), title: format!("{done}{}{hours}", t.name), from, to, details: rooms.join(", ") });
    }
    for h in hires(&all, &items(conn)?) {
        let first = h.ids.first().copied().unwrap_or(0);
        for (word, day, uid) in [("Pick up", h.pick_up, "pickup"), ("Return", h.back, "return")] {
            if let Some(day) = day {
                out.push(Entry { uid: format!("{uid}-{first}"), title: format!("{word}: {}", h.name), from: day, to: day, details: h.tasks.join(", ") });
            }
        }
    }
    Ok(out)
}
