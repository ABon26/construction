import datetime
import shutil
import subprocess

import pytest
from conftest import KEY, ROOT

DASH = {"X-Construction-Key": KEY}


@pytest.fixture
def plan(site):
    project = site.ok("POST", "/api/projects", {"name": " Bathroom   and hallway "})["id"]
    bath = site.ok("POST", "/api/rooms", {"project_id": project, "name": "Bathroom"})["id"]
    hall = site.ok("POST", "/api/rooms", {"project_id": project, "name": "Hallway"})["id"]

    def task(name, **more):
        return site.ok("POST", "/api/tasks", {"project_id": project, "name": name, **more})["id"]

    tiles = task("Remove old tiles", start="2027-01-02", hours=6, room_ids=[bath])
    pipes = task("New water pipes", start="2027-01-09", end="2027-01-10", hours=10, room_ids=[bath, hall])
    walls = task("Close the walls", start="2027-01-16", hours=5, room_ids=[bath])
    site.ok("POST", f"/api/tasks/{pipes}/links", {"after_id": tiles})
    site.ok("POST", f"/api/tasks/{walls}/links", {"after_id": pipes})
    return {"project": project, "bath": bath, "hall": hall, "tiles": tiles, "pipes": pipes, "walls": walls, "task": task}


def one(state, kind, number):
    return next(x for x in state[kind] if x["id"] == number)


def test_names_rooms_and_dates(site, plan):
    state = site.ok("GET", "/api/state")
    assert state["projects"][0]["name"] == "Bathroom and hallway"
    assert one(state, "tasks", plan["tiles"])["end"] == "2027-01-02"
    assert one(state, "tasks", plan["pipes"])["room_ids"] == [plan["bath"], plan["hall"]]
    assert site.call("POST", "/api/tasks", {"project_id": plan["project"], "name": "  "})[0] == 400
    assert site.call("PUT", f"/api/tasks/{plan['tiles']}", {"end": "2027-01-01"})[0] == 400
    assert site.call("PUT", f"/api/tasks/{plan['tiles']}", {"hours": -1})[0] == 400
    assert site.call("PUT", "/api/tasks/999", {"name": "x"})[0] == 404


def test_moving_a_task_to_another_project_keeps_its_links(site, plan):
    other = site.ok("POST", "/api/projects", {"name": "Kitchen"})["id"]
    room = site.ok("POST", "/api/rooms", {"project_id": other, "name": "Kitchen"})["id"]
    assert site.call("PUT", f"/api/tasks/{plan['pipes']}", {"project_id": other, "room_ids": [plan["bath"]]})[0] == 400
    assert site.call("PUT", f"/api/tasks/{plan['pipes']}", {"project_id": 999})[0] == 404
    state = site.ok("PUT", f"/api/tasks/{plan['pipes']}", {"project_id": other, "room_ids": [room]})
    moved = one(state, "tasks", plan["pipes"])
    assert (moved["project_id"], moved["room_ids"], moved["after"]) == (other, [room], [plan["tiles"]])
    assert one(state, "tasks", plan["walls"])["after"] == [plan["pipes"]]
    assert one(state, "tasks", plan["walls"])["project_id"] == plan["project"]  # only this task moved
    back = site.ok("PUT", f"/api/tasks/{plan['pipes']}", {"project_id": plan["project"]})
    assert one(back, "tasks", plan["pipes"])["room_ids"] == []


def test_circles_are_refused(site, plan):
    status, answer = site.call("POST", f"/api/tasks/{plan['tiles']}/links", {"after_id": plan["walls"]})
    assert status == 400 and "circle" in answer["error"]
    assert site.call("POST", f"/api/tasks/{plan['tiles']}/links", {"after_id": plan["tiles"]})[0] == 400


def test_moving_warns_and_moves_the_followers(site, plan):
    answer = site.ok("PUT", f"/api/tasks/{plan['pipes']}", {"start": "2027-01-16"})
    assert answer["moved"] == {"task_id": plan["pipes"], "days": 7, "count": 1}
    assert one(answer, "tasks", plan["pipes"])["end"] == "2027-01-17"
    assert answer["conflicts"] == [{"task_id": plan["walls"], "after_id": plan["pipes"]}]
    after = site.ok("POST", f"/api/tasks/{plan['pipes']}/move-following", {"days": 7})
    assert one(after, "tasks", plan["walls"])["start"] == "2027-01-23"
    assert one(after, "tasks", plan["tiles"])["start"] == "2027-01-02"
    assert after["conflicts"] == []


def add(site, task, kind, name, **more):
    return site.ok("POST", "/api/items", {"task_id": task, "kind": kind, "name": name, **more})["id"]


def rows(site):
    return {row["title"]: row for row in site.ok("GET", "/internal/tasks", headers=DASH)["rows"]}


def test_buy_and_hire_reach_the_tasks_page(site, plan):
    cables = plan["task"]("Electrical cables", start="2027-01-09")
    add(site, plan["pipes"], "buy", "22 mm water pipe")
    add(site, plan["pipes"], "hire", "Wall chaser")
    add(site, cables, "hire", "wall chaser")
    site.ok("PUT", f"/api/tasks/{plan['walls']}", {"show_on_tasks": True})
    found = rows(site)
    assert set(found) == {"Buy for: New water pipes", "Return: Wall chaser", "Close the walls"}  # the machine is listed once
    buy = found["Buy for: New water pipes"]
    assert buy["due"] == "2027-01-09"
    assert [e["name"] for e in buy["entries"]] == ["22 mm water pipe", "Hire: Wall chaser"]
    assert found["Return: Wall chaser"]["due"] == "2027-01-11"

    for entry in buy["entries"]:
        site.ok("POST", "/internal/tick", {"ref": entry["ref"], "done": True}, DASH)
    state = site.ok("GET", "/api/state")
    assert [i["got"] for i in state["items"]] == [True, True, True]  # ticked there, ticked here
    assert all(e["done"] for e in rows(site)["Buy for: New water pipes"]["entries"])  # stays today, so a slip can be undone
    site.ok("POST", "/internal/tick", {"ref": found["Close the walls"]["entries"][0]["ref"], "done": True}, DASH)
    assert one(site.ok("GET", "/api/state"), "tasks", plan["walls"])["done"]


def test_internal_addresses_need_the_key_and_no_proxy(site, plan):
    assert site.call("GET", "/internal/tasks")[0] == 404
    assert site.call("GET", "/internal/tasks", headers={"X-Construction-Key": "wrong"})[0] == 404
    assert site.call("GET", "/internal/tasks", headers={**DASH, "X-Forwarded-For": "1.2.3.4"})[0] == 404


def test_sign_in_and_cross_site(site, plan, fake):
    fake.user = "grytsje"
    assert site.call("GET", "/api/state")[0] == 403
    fake.auth_status = 401
    assert site.call("GET", "/api/state")[0] == 401
    assert site.call("GET", "/")[0] == 401
    fake.auth_status, fake.user = 200, "alex"
    assert site.call("POST", "/api/projects", {"name": "x"}, {"Origin": "https://evil.example"})[0] == 403


def test_the_calendar_link(site, plan, fake):
    add(site, plan["tiles"], "hire", "Demolition hammer")
    link = site.ok("GET", "/api/state")["calendar_url"]
    path = link.removeprefix("https://construction.bonhage.nl")
    fake.auth_status = 401  # Proton has no sign-in
    status, text = site.call("GET", path)
    assert status == 200
    assert "SUMMARY:New water pipes (10 h)\r\nDESCRIPTION:Bathroom\\, Hallway" in text
    assert "DTSTART;VALUE=DATE:20270109\r\nDTEND;VALUE=DATE:20270111" in text
    assert "SUMMARY:Return: Demolition hammer" in text
    assert site.call("GET", "/cal/wrong.ics")[0] == 404
    fake.auth_status = 200
    site.ok("POST", "/api/calendar/new-link")
    assert site.call("GET", path)[0] == 404
    entries = site.ok("GET", "/internal/calendar", headers=DASH)["entries"]
    assert {"title": "Remove old tiles (6 h)", "from": "2027-01-02", "to": "2027-01-02"} in entries


def test_notes_links_from_both_sides(site, plan, fake):
    assert site.ok("GET", "/api/notes/search?q=")["notes"][0]["title"] == "Tile ideas"
    site.ok("POST", "/api/notes/link", {"room_id": plan["bath"], "note_id": 1})
    made = site.ok("POST", "/api/notes/new", {"task_id": plan["pipes"], "title": "Measurements"})
    assert {l["title"] for l in made["links"]} == {"Tile ideas", "Measurements"}
    assert site.call("POST", "/api/notes/link", {"room_id": plan["bath"], "note_id": 77})[0] == 400  # not a private note
    assert all(key == KEY for path, key in fake.seen if path.startswith("/internal"))

    view = site.ok("GET", "/internal/notes/1", headers=DASH)
    assert [l["name"] for l in view["links"]] == ["Bathroom"]
    view = site.ok("POST", "/internal/notes/1/links", {"task_id": plan["walls"], "title": "Tile ideas"}, DASH)
    assert [l["name"] for l in view["links"]] == ["Bathroom", "Close the walls"]
    view = site.ok("DELETE", f"/internal/notes/1/links/{view['links'][0]['id']}", headers=DASH)
    assert [l["name"] for l in view["links"]] == ["Close the walls"]

    del fake.notes[1]  # deleted, or moved to Work: it disappears
    assert [l["title"] for l in site.ok("GET", "/api/state")["links"]] == ["Measurements"]


def test_removing_takes_what_hangs_on_it(site, plan):
    add(site, plan["pipes"], "buy", "Pipe")
    state = site.ok("DELETE", f"/api/tasks/{plan['pipes']}")
    assert state["items"] == [] and one(state, "tasks", plan["walls"])["after"] == []
    state = site.ok("DELETE", f"/api/projects/{plan['project']}")
    assert state["rooms"] == state["tasks"] == state["projects"] == []


def test_pages_are_safe(site):
    for path in ("/", "/static/app.js", "/static/style.css"):
        assert site.call("GET", path)[0] == 200
    assert site.call("GET", "/static/%2e%2e/Cargo.toml")[0] == 404
    for file in (ROOT / "static").glob("*.js"):
        text = file.read_text()
        assert "innerHTML" not in text and ".setAttribute(\"style\"" not in text, file.name


def test_page_rules():
    node = shutil.which("node")
    assert node, "Node is needed for this test"
    subprocess.run([node, "--test", str(ROOT / "tests" / "js" / "planfmt.test.mjs")], check=True)
