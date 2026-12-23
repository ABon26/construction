//! The addresses of the site.
use std::path::{Component, Path as FsPath};

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Request};
use axum::http::{header, HeaderName, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::Router;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::error::{bad, error_response, Failure, Res};
use crate::plan::{self, Data};
use crate::{auth, config, db, feed, notes};

/// Runs a job on a worker thread with its own connection, in one transaction.
async fn run<F>(job: F) -> Response
where
    F: FnOnce(&Connection) -> Res<Value> + Send + 'static,
{
    let result = tokio::task::spawn_blocking(move || -> Res<Value> {
        let conn = db::connect()?;
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let answer = job(&conn)?;
        conn.execute_batch("COMMIT")?;
        Ok(answer)
    })
    .await;
    match result {
        Ok(Ok(value)) => axum::Json(value).into_response(),
        Ok(Err(failure)) => failure.into_response(),
        Err(_) => Failure::Server("a worker stopped".into()).into_response(),
    }
}

fn object(body: &[u8]) -> Res<Data> {
    match serde_json::from_slice::<Value>(body) {
        Ok(Value::Object(map)) => Ok(map),
        _ => bad("The request was not understood."),
    }
}

async fn change<F>(body: Bytes, job: F) -> Response
where
    F: FnOnce(&Connection, Data) -> Res<Value> + Send + 'static,
{
    match object(&body) {
        Ok(data) => run(move |conn| job(conn, data)).await,
        Err(failure) => failure.into_response(),
    }
}

fn token(conn: &Connection) -> Res<String> {
    let found: Option<String> = conn.query_row("SELECT value FROM settings WHERE key = 'calendar_token'", [], |r| r.get(0)).optional()?;
    match found {
        Some(token) => Ok(token),
        None => new_token(conn),
    }
}

fn new_token(conn: &Connection) -> Res<String> {
    let bytes: [u8; 24] = rand::random();
    let token = hex::encode(bytes);
    conn.execute(
        "INSERT INTO settings (key, value) VALUES ('calendar_token', ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [&token],
    )?;
    Ok(token)
}

/// Everything the page draws. Every change answers with this too, so the page is never out of step.
fn state(conn: &Connection) -> Res<Value> {
    let named = |sql: &str| -> Res<Vec<(i64, i64, String)>> {
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    };
    let projects: Vec<Value> = named("SELECT id, 0, name FROM projects ORDER BY id")?.into_iter().map(|(id, _, name)| json!({"id": id, "name": name})).collect();
    let rooms: Vec<Value> = named("SELECT id, project_id, name FROM rooms ORDER BY name COLLATE NOCASE, id")?
        .into_iter()
        .map(|(id, project_id, name)| json!({"id": id, "project_id": project_id, "name": name}))
        .collect();
    let all = plan::tasks(conn)?;
    let list = plan::items(conn)?;
    let items: Vec<Value> = list
        .iter()
        .filter_map(|i| {
            let task = all.iter().find(|t| t.id == i.task_id)?;
            let (needed, back) = plan::item_days(i, task);
            Some(json!({"id": i.id, "task_id": i.task_id, "kind": i.kind, "name": i.name, "pick_up": i.pick_up.map(plan::iso), "return_day": i.return_day.map(plan::iso),
                "needed": needed.map(plan::iso), "back": back.map(plan::iso), "got": i.got_on.is_some(), "returned": i.returned_on.is_some()}))
        })
        .collect();
    let hires: Vec<Value> = plan::hires(&all, &list)
        .iter()
        .filter(|h| h.ids.len() > 1)
        .map(|h| json!({"ids": h.ids, "name": h.name, "tasks": h.tasks, "pick_up": h.pick_up.map(plan::iso), "back": h.back.map(plan::iso)}))
        .collect();
    let conflicts: Vec<Value> = plan::conflicts(&all).into_iter().map(|(task, after)| json!({"task_id": task, "after_id": after})).collect();
    let tasks: Vec<Value> = all
        .iter()
        .map(|t| {
            json!({"id": t.id, "project_id": t.project_id, "name": t.name, "start": t.start.map(plan::iso), "end": t.end.map(plan::iso),
                "hours": t.hours, "done": t.done_on.is_some(), "show_on_tasks": t.show_on_tasks, "room_ids": t.rooms, "after": t.after})
        })
        .collect();
    Ok(json!({
        "today": plan::iso(plan::today()), "projects": projects, "rooms": rooms, "tasks": tasks, "items": items, "shared_hires": hires,
        "conflicts": conflicts, "links": notes::links(conn)?, "notes_on": !config::NOTES_URL.is_empty() && !config::KEY.is_empty(),
        "notes_url": *config::NOTES_PUBLIC_URL,
        "calendar_url": format!("https://{}/cal/{}.ics", *config::PUBLIC_HOST, token(conn)?),
    }))
}

fn with_state(conn: &Connection, extra: Vec<(&str, Value)>) -> Res<Value> {
    let mut answer = state(conn)?;
    for (name, value) in extra {
        answer[name] = value;
    }
    Ok(answer)
}

/// A number in the address. Anything else is "not found".
fn number(text: &str) -> Res<i64> {
    text.parse::<i64>().ok().filter(|n| *n > 0).ok_or(Failure::NotFound)
}

async fn show_state() -> Response {
    run(state).await
}

fn table(kind: &str) -> Res<&'static str> {
    match kind {
        "projects" => Ok("projects"),
        "rooms" => Ok("rooms"),
        "tasks" => Ok("tasks"),
        "items" => Ok("items"),
        _ => Err(Failure::NotFound),
    }
}

async fn add(Path(kind): Path<String>, body: Bytes) -> Response {
    change(body, move |conn, data| {
        let id = match table(&kind)? {
            "projects" => plan::add_project(conn, &data)?,
            "rooms" => plan::add_room(conn, &data)?,
            "tasks" => plan::add_task(conn, &data)?,
            _ => plan::add_item(conn, &data)?,
        };
        with_state(conn, vec![("id", json!(id))])
    })
    .await
}

async fn edit(Path((kind, id)): Path<(String, String)>, body: Bytes) -> Response {
    change(body, move |conn, data| {
        let id = number(&id)?;
        let mut extra = Vec::new();
        match table(&kind)? {
            "tasks" => {
                if let Some(moved) = plan::change_task(conn, id, &data)? {
                    extra.push(("moved", moved));
                }
            }
            "items" => plan::change_item(conn, id, &data)?,
            other => plan::rename(conn, other, id, &data)?,
        }
        with_state(conn, extra)
    })
    .await
}

async fn erase(Path((kind, id)): Path<(String, String)>) -> Response {
    run(move |conn| {
        plan::remove(conn, table(&kind)?, number(&id)?)?;
        state(conn)
    })
    .await
}

async fn add_link(Path(id): Path<String>, body: Bytes) -> Response {
    change(body, move |conn, data| {
        plan::add_link(conn, number(&id)?, &data)?;
        state(conn)
    })
    .await
}

async fn remove_link(Path((id, after)): Path<(String, String)>) -> Response {
    run(move |conn| {
        plan::remove_link(conn, number(&id)?, number(&after)?)?;
        state(conn)
    })
    .await
}

async fn move_following(Path(id): Path<String>, body: Bytes) -> Response {
    change(body, move |conn, data| {
        plan::move_following(conn, number(&id)?, &data)?;
        state(conn)
    })
    .await
}

async fn search_notes(uri: Uri) -> Response {
    let query = uri.query().unwrap_or("").strip_prefix("q=").unwrap_or("").replace('+', " ");
    let query = percent_decode(&query);
    match tokio::task::spawn_blocking(move || notes::search(&query)).await {
        Ok(Ok(value)) => axum::Json(value).into_response(),
        Ok(Err(failure)) => failure.into_response(),
        Err(_) => Failure::Server("a worker stopped".into()).into_response(),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let hexed = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten().and_then(|h| hex::decode(h).ok());
        match hexed {
            Some(value) => {
                out.extend(value);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn link_note(body: Bytes) -> Response {
    change(body, |conn, data| {
        notes::link(conn, &data)?;
        state(conn)
    })
    .await
}

async fn new_note(body: Bytes) -> Response {
    change(body, |conn, data| {
        let id = notes::new_note(conn, &data)?;
        with_state(conn, vec![("note_id", json!(id))])
    })
    .await
}

async fn unlink_note(Path(id): Path<String>) -> Response {
    run(move |conn| {
        conn.execute("DELETE FROM note_links WHERE id = ?", [number(&id)?])?;
        state(conn)
    })
    .await
}

async fn renew_calendar() -> Response {
    run(|conn| {
        new_token(conn)?;
        state(conn)
    })
    .await
}

// --- the calendar link (no sign-in: the long secret in the address is the key) ----------------
async fn calendar_feed(Path(file): Path<String>) -> Response {
    let result = tokio::task::spawn_blocking(move || -> Res<String> {
        let conn = db::connect()?;
        let token = token(&conn)?;
        if !same(&file, &format!("{token}.ics")) {
            return Err(Failure::NotFound);
        }
        let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string();
        Ok(feed::ics(&plan::calendar(&conn)?, &stamp))
    })
    .await;
    match result {
        Ok(Ok(text)) => ([(header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (header::CACHE_CONTROL, "private, no-store")], text).into_response(),
        Ok(Err(failure)) => failure.into_response(),
        Err(_) => Failure::Server("a worker stopped".into()).into_response(),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// --- for the dashboard and the notes app (Docker network only, with the shared key) -----------
async fn internal_only(request: Request, next: Next) -> Response {
    let headers = request.headers();
    let through_caddy = headers.contains_key("x-forwarded-for") || headers.contains_key("x-forwarded-host");
    let given = headers.get("x-construction-key").and_then(|v| v.to_str().ok()).unwrap_or("");
    if through_caddy || config::KEY.is_empty() || !same(given, &config::KEY) {
        return error_response("Not found.", StatusCode::NOT_FOUND);
    }
    next.run(request).await
}

async fn internal_tasks() -> Response {
    run(|conn| Ok(json!({"today": plan::iso(plan::today()), "rows": plan::todo_rows(conn, plan::today())?}))).await
}

async fn internal_tick(body: Bytes) -> Response {
    change(body, |conn, data| {
        plan::tick(conn, &data)?;
        Ok(json!({"today": plan::iso(plan::today()), "rows": plan::todo_rows(conn, plan::today())?}))
    })
    .await
}

async fn internal_calendar() -> Response {
    run(|conn| {
        let entries: Vec<Value> = plan::calendar(conn)?
            .iter()
            .map(|e| json!({"title": e.title, "from": plan::iso(e.from), "to": plan::iso(e.to)}))
            .collect();
        Ok(json!({"entries": entries}))
    })
    .await
}

/// The rooms and open tasks a note can be linked to, and the links one note has.
fn note_view(conn: &Connection, note: i64) -> Res<Value> {
    let mut st = conn.prepare(
        "SELECT 'room', r.id, r.name, p.name FROM rooms r JOIN projects p ON p.id = r.project_id
         UNION ALL SELECT 'task', t.id, t.name, p.name FROM tasks t JOIN projects p ON p.id = t.project_id
         ORDER BY 1, 4, 3",
    )?;
    let targets = st
        .query_map([], |r| {
            Ok(json!({"kind": r.get::<_, String>(0)?, "id": r.get::<_, i64>(1)?, "name": r.get::<_, String>(2)?, "project": r.get::<_, String>(3)?}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut st = conn.prepare(
        "SELECT l.id, l.room_id, l.task_id, COALESCE(r.name, t.name) FROM note_links l
         LEFT JOIN rooms r ON r.id = l.room_id LEFT JOIN tasks t ON t.id = l.task_id WHERE l.note_id = ? ORDER BY l.room_id IS NULL, 4",
    )?;
    let links = st
        .query_map([note], |r| {
            let room: Option<i64> = r.get(1)?;
            let task: Option<i64> = r.get(2)?;
            let (kind, target) = match room {
                Some(id) => ("room", id),
                None => ("task", task.unwrap_or(0)),
            };
            Ok(json!({"id": r.get::<_, i64>(0)?, "kind": kind, "target_id": target, "name": r.get::<_, String>(3)?}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({"url": format!("https://{}", *config::PUBLIC_HOST), "targets": targets, "links": links}))
}

async fn internal_note(Path(note): Path<String>) -> Response {
    run(move |conn| note_view(conn, number(&note)?)).await
}

async fn internal_note_link(Path(note): Path<String>, body: Bytes) -> Response {
    change(body, move |conn, data| {
        let note = number(&note)?;
        let (room, task) = notes::target(conn, &data)?;
        let title = data.get("title").and_then(Value::as_str).unwrap_or("").chars().take(200).collect::<String>();
        let title = if title.trim().is_empty() { "Untitled note".to_string() } else { title };
        notes::store(conn, &notes::Note { id: note, title }, room, task)?;
        note_view(conn, note)
    })
    .await
}

async fn internal_note_unlink(Path((note, id)): Path<(String, String)>) -> Response {
    run(move |conn| {
        let note = number(&note)?;
        conn.execute("DELETE FROM note_links WHERE id = ? AND note_id = ?", params![number(&id)?, note])?;
        note_view(conn, note)
    })
    .await
}

// --- pages -----------------------------------------------------------------------------------
async fn send_static(path: &str) -> Response {
    let relative = FsPath::new(path);
    if path.is_empty() || !relative.components().all(|c| matches!(c, Component::Normal(_))) {
        return Failure::NotFound.into_response();
    }
    let kind = match relative.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        _ => "application/octet-stream",
    };
    match tokio::fs::read(config::STATIC_DIR.join(relative)).await {
        Ok(bytes) => ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, "no-cache")], Body::from(bytes)).into_response(),
        Err(_) => Failure::NotFound.into_response(),
    }
}

async fn index() -> Response {
    send_static("index.html").await
}

async fn static_file(Path(path): Path<String>) -> Response {
    send_static(&path).await
}

async fn health() -> Response {
    axum::Json(json!({"ok": true})).into_response()
}

async fn fallback() -> Response {
    Failure::NotFound.into_response()
}

const SECURITY_HEADERS: [(&str, &str); 4] = [
    (
        "content-security-policy",
        "default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self' https://dashboard.bonhage.nl; \
         connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
    ),
    ("x-content-type-options", "nosniff"),
    ("referrer-policy", "same-origin"),
    ("x-frame-options", "DENY"),
];

/// Refuses changes that another website made in your name, and adds security headers.
async fn security(request: Request, next: Next) -> Response {
    let unsafe_method = matches!(*request.method(), Method::POST | Method::PUT | Method::PATCH | Method::DELETE);
    let mut response = None;
    if unsafe_method {
        let headers = request.headers();
        let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
        let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).filter(|v| !v.is_empty());
        let fetch_site = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()).unwrap_or("");
        let foreign = origin.is_some_and(|o| o.split_once("://").is_none_or(|(_, rest)| rest.trim_end_matches('/') != host));
        if foreign || !matches!(fetch_site, "" | "same-origin" | "none") {
            response = Some(error_response("Request refused.", StatusCode::FORBIDDEN));
        }
    }
    let mut response = match response {
        Some(refused) => refused,
        None => next.run(request).await,
    };
    for (name, value) in SECURITY_HEADERS {
        response.headers_mut().insert(HeaderName::from_static(name), HeaderValue::from_static(value));
    }
    response
}

pub fn router() -> Router {
    let signed_in = Router::new()
        .route("/", get(index))
        .route("/static/{*path}", get(static_file))
        .route("/api/health", get(health))
        .route("/api/state", get(show_state))
        .route("/api/{kind}", post(add))
        .route("/api/{kind}/{id}", put(edit).delete(erase))
        .route("/api/tasks/{id}/links", post(add_link))
        .route("/api/tasks/{id}/links/{after}", delete(remove_link))
        .route("/api/tasks/{id}/move-following", post(move_following))
        .route("/api/notes/search", get(search_notes))
        .route("/api/notes/link", post(link_note))
        .route("/api/notes/new", post(new_note))
        .route("/api/notes/link/{id}", delete(unlink_note))
        .route("/api/calendar/new-link", post(renew_calendar))
        .fallback(fallback)
        .layer(middleware::from_fn(auth::middleware));
    let internal = Router::new()
        .route("/internal/tasks", get(internal_tasks))
        .route("/internal/tick", post(internal_tick))
        .route("/internal/calendar", get(internal_calendar))
        .route("/internal/notes/{note}", get(internal_note))
        .route("/internal/notes/{note}/links", post(internal_note_link))
        .route("/internal/notes/{note}/links/{id}", delete(internal_note_unlink))
        .layer(middleware::from_fn(internal_only));
    Router::new()
        .route("/cal/{file}", get(calendar_feed))
        .merge(internal)
        .merge(signed_in)
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(security))
}
