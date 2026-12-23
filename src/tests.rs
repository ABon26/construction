use crate::plan::*;

fn day(text: &str) -> Option<chrono::NaiveDate> {
    parse_day(text)
}

fn task(id: i64, start: &str, end: &str, after: &[i64]) -> Task {
    Task { id, project_id: 1, name: format!("t{id}"), start: day(start), end: day(end), hours: 0.0, done_on: None, show_on_tasks: false, rooms: vec![], after: after.to_vec() }
}

#[test]
fn followers_go_through_the_whole_chain() {
    let all = vec![task(1, "", "", &[]), task(2, "", "", &[1]), task(3, "", "", &[2]), task(4, "", "", &[])];
    assert_eq!(followers(&all, 1), vec![2, 3]);
    assert!(followers(&all, 4).is_empty());
}

#[test]
fn the_same_day_is_not_a_conflict() {
    let all = vec![task(1, "2027-01-09", "2027-01-10", &[]), task(2, "2027-01-10", "2027-01-10", &[1]), task(3, "2027-01-09", "2027-01-09", &[1])];
    assert_eq!(conflicts(&all), vec![(3, 1)]);
}
