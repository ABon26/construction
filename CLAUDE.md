# Construction planner (construction.bonhage.nl)

Personal app for one user (the owner). He is not a professional programmer: explain changes in plain language, keep it simple.
Text for the user is in English. He mostly uses a phone: check pages at 390 and 320 px first.

## Decided with him (23 Dec 2026)
- Several projects, organised by room; a task can be in several rooms (its hours count once). Only for him.
- Tasks have start, end and hours. He picks the dates. Links between tasks; a warning when a task starts before what it waits
  for; moving a task offers "Move following tasks too". **No weekly hours budget and no "week is full" warning** (he removed it).
- Buy and hire lists per task, **no costs**. "Buy for: task" appears on the dashboard's Tasks page, dated the day needed (not
  earlier); hired things have pick-up and return dates; one machine for overlapping tasks is listed once. A task can be ticked
  "show on my Tasks page". Ticking there ticks here.
- The planning shows in the dashboard's month view and in Proton Calendar (a secret link without sign-in, his choice).
- Flow diagram on the page itself. Note links from both sides, **private notes only**, only the title shown here.

- A task can be moved to another project or room (25 Dec): only that task moves and **its links stay**, also across projects.
  New links are still made within one project.

## Parts
- Rust: `src/plan.rs` (all the rules), `server.rs` (addresses), `feed.rs` (calendar file), `notes.rs` (asks the notes app),
  `auth.rs` / `http.rs` (copied from the notes app). Pages: `static/` (plain JavaScript, no build step; text only, never innerHTML).
- `/internal/*` is for the dashboard and the notes app: shared `CONSTRUCTION_KEY`, refused when it came through Caddy.
- `/cal/<secret>.ics` needs no sign-in. Everything else: Authelia plus `CONSTRUCTION_ALLOWED_USERS: alex`.
- `data/` is private: never commit, delete or overwrite it. Database changes are additive only.
- Tests: `cargo test --release` and `python3 -m pytest tests` (needs the release build and Node).
- GitHub Actions builds the program (the server is too small); `update.sh` downloads it from the branch `built`.

## Not tried yet
The real server, Docker build, real Authelia, a real Proton subscription, a real phone.
