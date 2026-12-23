-- AUTOINCREMENT everywhere: a number is never used again, so an old link or tick can never land on something new.
CREATE TABLE IF NOT EXISTS projects (
    id   INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS rooms (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name       TEXT NOT NULL
);
-- start_day / end_day: empty while not planned yet. show_on_tasks: also listed on the dashboard's Tasks page.
CREATE TABLE IF NOT EXISTS tasks (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id    INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name          TEXT NOT NULL,
    start_day     TEXT,
    end_day       TEXT,
    hours         REAL NOT NULL DEFAULT 0,
    done_on       TEXT,
    show_on_tasks INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS task_rooms (
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    room_id INTEGER NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    PRIMARY KEY (task_id, room_id)
);
-- task_id waits for after_id.
CREATE TABLE IF NOT EXISTS deps (
    task_id  INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    after_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    PRIMARY KEY (task_id, after_id)
);
-- kind: buy | hire. got_on: bought or picked up. pick_up / return_day empty = follow the task's dates.
CREATE TABLE IF NOT EXISTS items (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id     INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    pick_up     TEXT,
    return_day  TEXT,
    got_on      TEXT,
    returned_on TEXT
);
-- A private note of the notes app linked to a room or a task. Only its number and title are kept here.
CREATE TABLE IF NOT EXISTS note_links (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    note_id INTEGER NOT NULL,
    title   TEXT NOT NULL,
    room_id INTEGER REFERENCES rooms(id) ON DELETE CASCADE,
    task_id INTEGER REFERENCES tasks(id) ON DELETE CASCADE,
    UNIQUE (note_id, room_id),
    UNIQUE (note_id, task_id)
);
CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
