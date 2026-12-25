use super::*;
use crate::metro::route::{off, tracks};

fn boxes(d: &Drawing) -> Vec<(Of, [f64; 4])> {
    d.parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { of, mid, size, angle, .. } if angle.abs() < 0.01 => {
                Some((*of, [mid[0] - size[0] / 2.0, mid[1] - size[1] / 2.0, mid[0] + size[0] / 2.0, mid[1] + size[1] / 2.0]))
            }
            _ => None,
        })
        .collect()
}

/// The ready maps: every line runs at 45 degrees, no two lines lie on each other, a line passes
/// each of its stations, and names stay off one another and off the lines.
#[test]
fn ready_maps_are_drawn_as_metro_maps() {
    for (i, (name, _)) in list::SAMPLES.iter().enumerate() {
        let m = list::sample(i).unwrap();
        assert!(m.lines.len() > 2 && m.stations.iter().any(|s| m.lines_at(s.id).len() > 1), "{name}");
        let st = style(&m);
        let t = tracks(&m, &st);
        for (l, path) in t.lines.iter().enumerate() {
            for w in path.windows(2) {
                let (dx, dy) = ((w[1].0[0] - w[0].0[0]).abs(), (w[1].0[1] - w[0].0[1]).abs());
                assert!(dx < 1e-6 || dy < 1e-6 || (dx - dy).abs() < 1e-3, "{name}, line {l}: {dx} by {dy}");
            }
        }
        for (id, l, p, _) in &t.calls {
            let near = t.lines[*l].windows(2).map(|w| off(*p, w[0].0, w[1].0)).fold(f64::MAX, f64::min);
            assert!(near < st.width * 0.3, "{name}: {} is {near} off its line", m.station(*id).unwrap().name);
        }
        for (a, p) in t.lines.iter().enumerate() {
            for q in &t.lines[a + 1..] {
                for w in p.windows(2) {
                    let mid = [(w[0].0[0] + w[1].0[0]) / 2.0, (w[0].0[1] + w[1].0[1]) / 2.0];
                    let near = q.windows(2).map(|v| off(mid, v[0].0, v[1].0)).fold(f64::MAX, f64::min);
                    let long = (w[1].0[0] - w[0].0[0]).hypot(w[1].0[1] - w[0].0[1]);
                    assert!(near > st.step * 0.9 || long < m.cell * 0.6, "{name}: two lines on each other");
                }
            }
        }
        let d = draw(&m);
        let b = boxes(&d);
        for (k, (of, a)) in b.iter().enumerate() {
            for (other, c) in &b[k + 1..] {
                let over = a[0] + 0.3 < c[2] && c[0] + 0.3 < a[2] && a[1] + 0.3 < c[3] && c[1] + 0.3 < a[3];
                assert!(of == other || !over, "{name}: {of:?} over {other:?}");
            }
        }
    }
}

#[test]
fn a_list_and_a_table_make_the_same_map() {
    let text = "Title: Buses = Invented\nEast = កើត #FF0000: Market > River = ទន្លេ > School\nNorth (ring) #00AA00: River > Temple -> Park\n";
    let m = list::from_text(text).unwrap();
    assert_eq!((m.title.as_str(), m.subtitle.as_str(), m.stations.len()), ("Buses", "Invented", 5));
    assert!(m.lines.iter().any(|l| l.ring && l.name == "North") && m.lines.iter().any(|l| l.name2 == "កើត"));
    let river = m.stations.iter().find(|s| s.name == "River").unwrap();
    assert_eq!((m.lines_at(river.id).len(), river.name2.as_str()), (2, "ទន្លេ"));
    // Written and read again.
    let again = list::from_text(&list::to_text(&m)).unwrap();
    assert_eq!(list::to_text(&again), list::to_text(&m));
    let table = list::from_rows(&list::to_rows(&m)).unwrap();
    assert_eq!((table.stations.len(), table.lines.len()), (5, 2));
    // A table's columns in another order, in Khmer, a line named once.
    let rows = [["ស្ថានីយ", "ខ្សែ"], ["A", "1"], ["B", ""], ["C", "2"], ["B", ""]].map(|r| r.map(str::to_string).to_vec());
    let t = list::from_rows(&rows).unwrap();
    assert_eq!((t.lines.len(), t.stations.len()), (2, 3));
    // Without headings.
    let t = list::from_text("1\tA\n1\tB\n2\tB\n2\tC").unwrap();
    assert_eq!((t.lines.len(), t.stations.len()), (2, 3));
    assert_eq!(list::from_text("A\nB\nC").unwrap().lines[0].stops.len(), 3);
    assert!(list::from_text("").is_err() && list::from_rows(&[]).is_err());
}

#[test]
fn an_edited_list_keeps_places() {
    let mut old = list::from_text("One: A > B > C\nTwo: D > B > E").unwrap();
    let b = old.stations.iter().find(|s| s.name == "B").unwrap().id;
    old.station_mut(b).unwrap().at = [7.0, 9.0];
    let new = list::from_text("One: A > B > X > C\nTwo: D > B > E > F").unwrap();
    let m = list::follow(&old, new);
    let at = |n: &str| m.stations.iter().find(|s| s.name == n).unwrap().at;
    assert_eq!(at("B"), [7.0, 9.0]);
    assert_eq!(at("X"), [(7.0 + at("C")[0]) / 2.0, (9.0 + at("C")[1]) / 2.0]);
    assert_eq!(at("F"), [at("E")[0] + 2.0, at("E")[1]]);
}

/// Two lines the same way are side by side and don't cross, whichever way each runs.
#[test]
fn lines_together_keep_their_sides() {
    let mut m = Metro::default();
    let ids: Vec<u32> =
        [[0.0, 0.0], [4.0, 0.0], [8.0, 4.0], [8.0, 8.0], [4.0, 12.0]].iter().map(|p| m.add_station("s", *p).unwrap()).collect();
    for back in [false, true, false] {
        let i = m.add_line("l").unwrap();
        m.lines[i].stops = if back { ids.iter().rev().copied().collect() } else { ids.clone() };
    }
    let st = style(&m);
    let t = tracks(&m, &st);
    assert_eq!(route::crossings(&t), 0);
    for (a, b) in [(0, 1), (0, 2), (1, 2)] {
        for (p, _) in &t.lines[a] {
            let near = t.lines[b].windows(2).map(|w| off(*p, w[0].0, w[1].0)).fold(f64::MAX, f64::min);
            assert!(near > st.step * 0.95, "{a} and {b}: {near}");
        }
    }
    // One capsule over the three.
    let d = draw(&m);
    let marks = d.parts.iter().filter(|p| matches!(p, Part::Path { of: Of::Station(_), .. })).count();
    assert_eq!(marks, 5);
}

#[test]
fn hostile_maps_are_held_and_empty_ones_drawn() {
    let mut m = Metro { size: f64::NAN, cell: -4.0, ..Metro::default() };
    let a = m.add_station("a".repeat(5000), [f64::INFINITY, 1e30]).unwrap();
    let i = m.add_line("x").unwrap();
    m.lines[i].stops = vec![a, a, 99, a];
    m.areas.push(Area { kind: AreaKind::River, name: "r".into(), points: vec![[f64::NAN, 0.0]], width: 1e9, color: None });
    m.clamp();
    assert!(m.stations[0].name.len() <= 200 && m.stations[0].at[0].is_finite() && m.lines[0].stops == vec![a]);
    let d = draw(&m);
    assert!(d.bounds.iter().all(|v| v.is_finite()));
    page(&m, &draw(&Metro::default()), 5.0);
    let v = serde_json::to_value(list::sample(0).unwrap()).unwrap();
    assert_eq!(serde_json::from_value::<Metro>(v).unwrap(), list::sample(0).unwrap());
}

/// A page takes a map of many stations, its marks joined, and draws it.
#[test]
fn a_page_holds_a_large_map() {
    let mut m = Metro { look: Look::Badges, ..Metro::default() };
    for l in 0..12 {
        let i = m.add_line(format!("Line {l}")).unwrap();
        for s in 0..30 {
            let id = m.add_station(format!("Stop {s}"), [f64::from(s) * 2.0, f64::from(l) * 2.0]).unwrap();
            m.lines[i].stops.push(id);
        }
    }
    let l = page(&m, &draw(&m), 5.0);
    let shapes = l.elements.iter().filter(|e| matches!(e.kind, rustgis_map::layout::ElementKind::Path(_))).count();
    assert!(shapes < 40, "{shapes}");
    let small = list::sample(2).unwrap();
    let l = page(&small, &draw(&small), 5.0);
    assert!(l.elements.iter().any(|e| e.group.is_some()) && l.elements.iter().any(|e| e.name == "Approval"));
    let px = crate::layout::render(&l, &mut [], 40.0, &Default::default()).unwrap();
    assert!(px.pixels().iter().any(|p| p.red() < 100));
}

/// A stop where its line turns is on the round of the turn, not at the corner cut off.
#[test]
fn a_stop_at_a_turn_is_on_its_line() {
    let mut m = list::from_text("A > B > C").unwrap();
    let ids: Vec<u32> = m.stations.iter().map(|s| s.id).collect();
    for (id, at) in ids.iter().zip([[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]]) {
        m.station_mut(*id).unwrap().at = at;
    }
    let d = draw(&m);
    let b = d.stations.iter().find(|s| s.0 == ids[1]).unwrap().1;
    assert!(b[0] < 4.0 * m.cell - 0.5 && b[1] > 0.5 && b[0] > 3.0 * m.cell && b[1] < m.cell, "{b:?}");
    let a = d.stations.iter().find(|s| s.0 == ids[0]).unwrap().1;
    assert!(a[0].abs() < 1e-6 && a[1].abs() < 1e-6);
}
