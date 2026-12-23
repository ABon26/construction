//! Asking the notes app (inside the Docker network) about private notes, and keeping the links.
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::error::{bad, Failure, Res};
use crate::plan::{id_of, Data};
use crate::{config, http};

pub struct Note {
    pub id: i64,
    pub title: String,
}

/// One blocking question. `body` = None is a GET.
fn ask(path: &str, body: Option<&Value>) -> Option<Value> {
    if config::NOTES_URL.is_empty() || config::KEY.is_empty() {
        return None;
    }
    let target = http::split_url(&format!("{}{path}", *config::NOTES_URL))?;
    let mut headers = vec![("X-Construction-Key", config::KEY.clone())];
    if body.is_some() {
        headers.push(("Content-Type", "application/json".to_string()));
    }
    let bytes = body.map(|b| b.to_string().into_bytes()).unwrap_or_default();
    let method = if body.is_some() { "POST" } else { "GET" };
    let (status, _, reply) = http::simple_request(&target, method, &headers, &bytes, Duration::from_secs(4), 1024 * 1024).ok()?;
    if !(200..300).contains(&status) {
        return None;
    }
    serde_json::from_slice(&reply).ok()
}

fn title_of(value: &Value) -> String {
    let title: String = value.as_str().unwrap_or("").chars().take(200).collect();
    if title.trim().is_empty() { "Untitled note".to_string() } else { title }
}

fn read(value: &Value) -> Option<Note> {
    Some(Note { id: value.get("id")?.as_i64()?, title: title_of(value.get("title")?) })
}

const AWAY: &str = "The notes app cannot be reached just now. Try again in a minute.";

fn list(path: &str) -> Option<Vec<Note>> {
    Some(ask(path, None)?.get("notes")?.as_array()?.iter().filter_map(read).collect())
}

pub fn search(query: &str) -> Res<Value> {
    let mut escaped = String::new();
    for byte in query.chars().take(100).collect::<String>().bytes() {
        if byte.is_ascii_alphanumeric() {
            escaped.push(byte as char);
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    let Some(found) = list(&format!("/internal/notes?q={escaped}")) else { return bad(AWAY) };
    Ok(json!({"notes": found.iter().map(|n| json!({"id": n.id, "title": n.title})).collect::<Vec<_>>()}))
}

fn private_note(id: i64) -> Res<Note> {
    let Some(found) = list(&format!("/internal/notes?ids={id}")) else { return bad(AWAY) };
    found.into_iter().find(|n| n.id == id).ok_or_else(|| Failure::Bad("That is not one of your private notes.".into()))
}

/// Where a link goes: exactly one of room_id and task_id, and it must exist.
pub fn target(conn: &Connection, data: &Data) -> Res<(Option<i64>, Option<i64>)> {
    let (room, task) = match (data.get("room_id"), data.get("task_id")) {
        (Some(r), None) => (Some(id_of(Some(r))?), None),
        (None, Some(t)) => (None, Some(id_of(Some(t))?)),
        _ => return bad("Choose a room or a task."),
    };
    let (table, id) = match room {
        Some(id) => ("rooms", id),
        None => ("tasks", task.unwrap_or(0)),
    };
    conn.query_row(&format!("SELECT 1 FROM {table} WHERE id = ?"), [id], |_| Ok(())).optional()?.ok_or(Failure::NotFound)?;
    Ok((room, task))
}

pub fn store(conn: &Connection, note: &Note, room: Option<i64>, task: Option<i64>) -> Res<()> {
    conn.execute(
        "INSERT OR IGNORE INTO note_links (note_id, title, room_id, task_id) VALUES (?, ?, ?, ?)",
        params![note.id, note.title, room, task],
    )?;
    conn.execute("UPDATE note_links SET title = ? WHERE note_id = ?", params![note.title, note.id])?;
    Ok(())
}

pub fn link(conn: &Connection, data: &Data) -> Res<()> {
    let (room, task) = target(conn, data)?;
    let note = private_note(id_of(data.get("note_id"))?)?;
    store(conn, &note, room, task)
}

/// Makes a new private note in the notes app and links it. Returns its number.
pub fn new_note(conn: &Connection, data: &Data) -> Res<i64> {
    let (room, task) = target(conn, data)?;
    let title = crate::plan::name_of(data.get("title"))?;
    let Some(note) = ask("/internal/notes", Some(&json!({"title": title}))).as_ref().and_then(read) else { return bad(AWAY) };
    store(conn, &note, room, task)?;
    Ok(note.id)
}

/// The links for the page. Titles are asked from the notes app; a note that is deleted or no longer private is left out. When the
/// notes app cannot be reached, the titles kept here are shown.
pub fn links(conn: &Connection) -> Res<Vec<Value>> {
    let mut st = conn.prepare("SELECT id, note_id, title, room_id, task_id FROM note_links ORDER BY title COLLATE NOCASE, id")?;
    let rows = st
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, Option<i64>>(4)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<i64> = rows.iter().map(|r| r.1).collect();
    ids.sort_unstable();
    ids.dedup();
    let asked = list(&format!("/internal/notes?ids={}", ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")));
    Ok(rows
        .into_iter()
        .filter_map(|(id, note_id, title, room_id, task_id)| {
            let title = match &asked {
                Some(found) => found.iter().find(|n| n.id == note_id)?.title.clone(),
                None => title,
            };
            Some(json!({"id": id, "note_id": note_id, "title": title, "room_id": room_id, "task_id": task_id}))
        })
        .collect())
}
