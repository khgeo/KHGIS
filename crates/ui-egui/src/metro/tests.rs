use super::*;

fn shown(mut app: RustGisApp, size: (f32, f32)) -> egui_kittest::Harness<'static, RustGisApp> {
    crate::doctabs::open(&mut app, crate::doctabs::Doc::Metro);
    let mut fonts = false;
    let mut h = egui_kittest::Harness::builder().with_size(vec2(size.0, size.1)).build_ui_state(
        move |ui, app: &mut RustGisApp| {
            if !fonts {
                crate::theme::install_fonts(ui.ctx(), &[], None);
                fonts = true;
                return;
            }
            keys(app, ui.ctx());
            show(app, ui);
        },
        app,
    );
    h.run_steps(3);
    h
}

fn click(h: &mut egui_kittest::Harness<'static, RustGisApp>, p: Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    // (Apart enough not to be a double click.)
    h.run_steps(30);
}

fn key(h: &mut egui_kittest::Harness<'static, RustGisApp>, key: Key) {
    h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// Where a place in cells is on the screen.
fn screen(h: &egui_kittest::Harness<'static, RustGisApp>, at: [f64; 2]) -> Pos2 {
    let st = &h.state().ui.metro;
    let (from, zoom) = st.view.unwrap();
    let cell = st.map().unwrap().cell;
    // The canvas starts under the buttons: found from the drawing's own response.
    let rect = h.ctx.read_response(egui::Id::unique("metro_canvas")).unwrap().rect;
    rect.min + (pos2((at[0] * cell) as f32, (at[1] * cell) as f32) - from) * zoom
}

#[test]
fn a_line_is_drawn_by_clicks_crossed_and_undone() {
    let mut app = RustGisApp::with_sample();
    app.ui.metro.add(Metro::default());
    app.ui.metro.tool = Tool::Line;
    let mut h = shown(app, (1100.0, 640.0));
    // Any click fixes the view; from then on the places are known.
    let rect = h.ctx.read_response(egui::Id::unique("metro_canvas")).unwrap().rect;
    click(&mut h, rect.left_top() + vec2(120.0, 200.0));
    let first = h.state().ui.metro.map().unwrap().stations[0].at;
    for d in [[4.0, 0.0], [8.0, 0.0]] {
        let p = screen(&h, [first[0] + d[0], first[1] + d[1]]);
        click(&mut h, p);
    }
    let m = h.state().ui.metro.map().unwrap().clone();
    assert_eq!((m.lines.len(), m.lines[0].stops.len(), m.stations.len()), (1, 3, 3), "{m:?}");
    // The name field has the keyboard; Enter there and the line goes on, its last station again ends it.
    let p = screen(&h, [first[0] + 8.0, first[1]]);
    click(&mut h, p);
    assert!(h.state().ui.metro.line.is_none());
    // A second line, its middle put on the first: they meet at a new station of both.
    for d in [[2.0, -3.0], [6.0, 0.0], [6.0, 3.0]] {
        let p = screen(&h, [first[0] + d[0], first[1] + d[1]]);
        click(&mut h, p);
    }
    h.state_mut().ui.metro.finish();
    let m = h.state().ui.metro.map().unwrap().clone();
    let met: Vec<u32> = m.stations.iter().map(|s| s.id).filter(|s| m.lines_at(*s).len() == 2).collect();
    assert_eq!((m.lines.len(), met.len(), m.lines[0].stops.len()), (2, 1, 4), "{m:?}");
    // Dragged with the Move tool, taken away with Delete, and brought back.
    h.state_mut().ui.metro.tool = Tool::Move;
    h.run_steps(60);
    let (a, b) = (screen(&h, [first[0] + 6.0, first[1]]), screen(&h, [first[0] + 6.0, first[1] - 1.0]));
    h.event(egui::Event::PointerMoved(a));
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    for k in 1..=4 {
        h.event(egui::Event::PointerMoved(a + (b - a) * (k as f32 / 4.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: b, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_eq!(h.state().ui.metro.map().unwrap().station(met[0]).unwrap().at, [first[0] + 6.0, first[1] - 1.0]);
    h.ctx.memory_mut(|m| m.stop_text_input());
    key(&mut h, Key::Delete);
    assert!(h.state().ui.metro.map().unwrap().station(met[0]).is_none());
    h.state_mut().ui.metro.undo(false);
    assert!(h.state().ui.metro.map().unwrap().station(met[0]).is_some());
}

#[test]
fn maps_are_kept_and_go_out() {
    let mut app = RustGisApp::with_sample();
    assert!(kept(&app).is_none() && bytes(&mut app, "png").is_err());
    let m = list::sample(1).unwrap();
    app.ui.metro.add(m.clone());
    assert!(crate::doctabs::tools_unsaved(&app));
    keep_in_project(&mut app);
    follow_project(&mut app);
    assert_eq!(app.ui.metro.maps, [m]);
    assert!(bytes(&mut app, "png").unwrap().starts_with(b"\x89PNG"));
    assert!(bytes(&mut app, "pdf").unwrap().starts_with(b"%PDF"));
    let svg = String::from_utf8(bytes(&mut app, "svg").unwrap()).unwrap();
    assert!(svg.contains("<svg") && svg.contains("Classify") && !svg.contains("<image"));
    for to in [To::Page, To::Layout, To::Document, To::Slide, To::Sheet] {
        send(&mut app, to).unwrap_or_else(|e| panic!("{to:?}: {e}"));
    }
    let l = app.session.project.layouts.last().unwrap();
    assert!(l.elements.iter().any(|e| e.name == "Composite" && e.group.is_some()), "to edit");
    // And from the sheet it made.
    from_sheet(&mut app).unwrap();
    let st = &app.ui.metro;
    assert_eq!((st.maps.len(), st.maps[1].stations.len()), (2, st.maps[0].stations.len()));
}

/// Each look, wide and on a phone, with something picked.
#[test]
fn it_draws_wide_and_narrow() {
    for (k, size) in [(1200.0, 700.0), (380.0, 640.0)].into_iter().enumerate() {
        for (n, (look, _)) in Look::ALL.into_iter().enumerate() {
            let mut app = RustGisApp::with_sample();
            let mut m = list::sample(1 + n % 2).unwrap();
            m.look = look;
            m.key = true;
            m.areas.push(Area {
                kind: AreaKind::River,
                name: "River".into(),
                points: vec![[0.0, 5.0], [6.0, 5.0], [9.0, 8.0]],
                width: 0.8,
                color: None,
            });
            m.areas.push(Area {
                kind: AreaKind::Park,
                name: "Park".into(),
                points: vec![[1.0, 1.0], [3.0, 1.0], [2.0, 1.5], [3.0, 3.0]],
                width: 0.8,
                color: None,
            });
            m.lines[0].stroke = metro::Stroke::Dashed;
            m.lines[1].stroke = metro::Stroke::Double;
            let id = m.stations[1].id;
            app.ui.metro.add(m);
            app.ui.metro.pick = [Some(Pick::Station(id)), Some(Pick::Line(0)), Some(Pick::Area(1)), Some(Pick::Key)][n];
            if k == 1 && n == 0 {
                app.ui.metro.list = app.ui.metro.map().map(list::to_text);
            }
            let h = shown(app, size);
            assert_eq!(h.state().ui.metro.maps.len(), 1);
        }
    }
    shown(RustGisApp::with_sample(), (900.0, 500.0));
}
