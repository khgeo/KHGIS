use super::*;

type Tab = egui_kittest::Harness<'static, RustGisApp>;

fn shown(mut app: RustGisApp, size: (f32, f32)) -> Tab {
    crate::doctabs::open(&mut app, crate::doctabs::Doc::Model3d);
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

fn empty() -> RustGisApp {
    let mut app = RustGisApp::with_sample();
    app.ui.model3d.add(Model { name: "Test".into(), ..Model::default() });
    app
}

fn press(h: &mut Tab, p: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

fn click(h: &mut Tab, p: Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(2);
    press(h, p, true);
    press(h, p, false);
    // (Apart enough not to be a double click.)
    h.run_steps(30);
}

fn drag(h: &mut Tab, a: Pos2, b: Pos2) {
    h.event(egui::Event::PointerMoved(a));
    h.run_steps(2);
    press(h, a, true);
    for k in 1..=5 {
        h.event(egui::Event::PointerMoved(a + (b - a) * (k as f32 / 5.0)));
        h.run_steps(1);
    }
    press(h, b, false);
    h.run_steps(30);
}

fn key(h: &mut Tab, key: Key) {
    h.event(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

fn say(h: &mut Tab, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(1);
    key(h, Key::Enter);
}

/// Where a place in the model is on the screen.
fn screen(h: &Tab, p: V3) -> Pos2 {
    let rect = h.ctx.read_response(egui::Id::unique("model3d_canvas")).unwrap().rect;
    let q = h.state().ui.model3d.camera.over(f64::from(rect.width()), f64::from(rect.height())).see(p).unwrap();
    rect.min + vec2(q[0] as f32, q[1] as f32)
}

fn solid(h: &Tab) -> &Solid {
    h.state().ui.model3d.solid().unwrap()
}

fn volume(h: &Tab) -> f64 {
    let s = solid(h);
    s.volume(&s.faces.keys().copied().collect()).unwrap_or_else(|| panic!("open: {s:?}"))
}

fn shot(h: &mut Tab, name: &str) {
    if let Ok(dir) = std::env::var("MODEL_SHOTS") {
        h.run_steps(2);
        h.render().unwrap().save(format!("{dir}/{name}.png")).unwrap();
    }
}

#[test]
fn a_room_is_drawn_with_the_mouse_and_exact_sizes() {
    let mut h = shown(empty(), (1100.0, 700.0));
    key(&mut h, Key::R);
    // A rectangle by two clicks, its size then typed.
    let (a, b) = (screen(&h, [2.0, 2.0, 0.0]), screen(&h, [9.0, 7.0, 0.0]));
    click(&mut h, a);
    h.event(egui::Event::PointerMoved(b));
    h.run_steps(2);
    shot(&mut h, "rect");
    click(&mut h, b);
    say(&mut h, "8,5");
    let s = solid(&h);
    let [lo, hi] = s.bounds(&s.used()).unwrap();
    assert!((hi[0] - lo[0] - 8.0).abs() < 1e-9 && (hi[1] - lo[1] - 5.0).abs() < 1e-9 && s.faces.len() == 1, "{lo:?} {hi:?}");
    // Pulled up by dragging, and made just so.
    key(&mut h, Key::P);
    let mid = [(lo[0] + hi[0]) / 2.0 + 0.7, (lo[1] + hi[1]) / 2.0, 0.0];
    let (a, b) = (screen(&h, mid), screen(&h, [mid[0], mid[1], 2.6]));
    drag(&mut h, a, b);
    assert!((volume(&h) / 40.0 - 2.6).abs() < 0.2, "{}", volume(&h));
    say(&mut h, "3.2");
    assert!((volume(&h) - 128.0).abs() < 1e-6);
    // A window on the near wall, pushed in and then right through.
    key(&mut h, Key::R);
    let on = |x: f64, z: f64| [lo[0] + x, lo[1], z];
    let (a, b) = (screen(&h, on(2.0, 1.0)), screen(&h, on(3.5, 2.2)));
    click(&mut h, a);
    click(&mut h, b);
    say(&mut h, "1.5,1.2");
    assert_eq!(solid(&h).faces.len(), 7);
    key(&mut h, Key::P);
    let a = screen(&h, on(2.6, 1.7));
    click(&mut h, a);
    let b = screen(&h, add(on(2.6, 1.7), [0.0, 0.7, 0.0]));
    h.event(egui::Event::PointerMoved(b));
    h.run_steps(2);
    shot(&mut h, "push");
    say(&mut h, "5");
    // Even with the far wall it opens a hole; a size typed goes the way it was going.
    assert!((volume(&h) - (128.0 - 1.5 * 1.2 * 5.0)).abs() < 1e-6, "{}", volume(&h));
    shot(&mut h, "hole");
    // Step by step back, and on again.
    let steps = h.state().ui.model3d.undo.len();
    for _ in 1..steps {
        h.state_mut().ui.model3d.undo(false);
    }
    assert!(solid(&h).faces.is_empty());
    for _ in 1..steps {
        h.state_mut().ui.model3d.undo(true);
    }
    assert!((volume(&h) - 119.0).abs() < 1e-6);
}

#[test]
fn lines_picks_moves_and_the_eraser() {
    let mut app = empty();
    app.ui.model3d.models[0].solid.draw_ring(&[[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [6.0, 4.0, 0.0], [0.0, 4.0, 0.0]]);
    let id = *app.ui.model3d.solid().unwrap().faces.keys().next().unwrap();
    let up = app.ui.model3d.solid().unwrap().plane(id).unwrap().n[2];
    app.ui.model3d.models[0].solid.push(id, 3.0 * up);
    let mut h = shown(app, (1100.0, 700.0));
    // A line over the top, from middle to middle.
    key(&mut h, Key::L);
    let (a, b) = (screen(&h, [0.0, 2.0, 3.0]), screen(&h, [6.0, 2.0, 3.0]));
    click(&mut h, a);
    click(&mut h, b);
    assert_eq!(solid(&h).faces.len(), 7);
    assert!(h.state().ui.model3d.act.is_none(), "ended where it met the edge");
    // It moved up: a roof. (Held to straight up by the arrow key.)
    key(&mut h, Key::M);
    let a = screen(&h, [2.0, 2.0, 3.0]);
    click(&mut h, a);
    key(&mut h, Key::ArrowUp);
    h.event(egui::Event::PointerMoved(screen(&h, [2.0, 2.0, 4.0])));
    h.run_steps(2);
    say(&mut h, "1.5");
    assert!((volume(&h) - (72.0 + 18.0)).abs() < 1e-6, "{}", volume(&h));
    shot(&mut h, "roof");
    // All of it picked with three clicks, and what is said of it.
    key(&mut h, Key::Escape);
    key(&mut h, Key::Space);
    let p = screen(&h, [3.2, 0.0, 1.4]);
    for _ in 0..3 {
        for pressed in [true, false] {
            // (All at once: a frame apart here is too long for one click after another.)
            let e = egui::Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            h.input_mut().events.push(e);
        }
    }
    h.run_steps(2);
    let st = &h.state().ui.model3d;
    assert_eq!((st.picked.faces.len(), st.picked.edges.len()), (7, 15));
    assert!(about(st).contains("90.00 m³"), "{}", about(st));
    // A copy beside it, twice over.
    h.state_mut().ui.model3d.tool = Tool::Move;
    let of = h.state().ui.model3d.picked.clone();
    h.state_mut().ui.model3d.last = None;
    let a = Act::Move { of, from: [0.0; 3], to: [8.0, 0.0, 0.0], copy: true, times: 1 };
    h.state_mut().ui.model3d.commit(&a);
    h.state_mut().ui.model3d.last = Some(a);
    h.run_steps(2);
    say(&mut h, "2x");
    assert_eq!(solid(&h).faces.len(), 21);
    // The ridge rubbed out takes the slopes with it.
    h.state_mut().ui.model3d.picked.clear();
    key(&mut h, Key::E);
    let p = screen(&h, [2.0, 2.0, 4.5]);
    click(&mut h, p);
    assert_eq!(solid(&h).faces.len(), 19);
    h.state_mut().ui.model3d.undo(false);
    assert_eq!(solid(&h).faces.len(), 21);
}

#[test]
fn models_are_kept_and_come_from_the_map() {
    let mut app = RustGisApp::with_sample();
    assert!(kept(&app).is_none());
    app.ui.model3d.add(Model { name: "House".into(), origin: None, solid: tools::house() });
    assert!(crate::doctabs::tools_unsaved(&app));
    keep_in_project(&mut app);
    let was = app.ui.model3d.models.clone();
    follow_project(&mut app);
    assert_eq!(app.ui.model3d.models, was);
    let text = r#"{"type":"FeatureCollection","features":[
        {"type":"Feature","properties":{"high":6},"geometry":{"type":"Polygon","coordinates":[[[104.9,11.5],[104.9002,11.5],[104.9002,11.5001],[104.9,11.5001],[104.9,11.5]],
            [[104.90005,11.50003],[104.90005,11.50007],[104.90015,11.50007],[104.90015,11.50003],[104.90005,11.50003]]]}},
        {"type":"Feature","properties":{"high":3},"geometry":{"type":"Polygon","coordinates":[[[104.9002,11.5],[104.9003,11.5],[104.9003,11.5001],[104.9002,11.5001],[104.9002,11.5]]]}}]}"#;
    app.run("layer.addDataText", json!({"fileName": "blocks.geojson", "name": "Blocks", "text": text})).unwrap();
    let id = app.session.map().layer_by_name("Blocks").unwrap().id;
    app.session.active_layer = Some(id);
    let e = rustgis_engine::map::effects::Extrusion { field: Some("high".into()), ..Default::default() };
    app.session.map_mut().layer_mut(id).unwrap().extrusion = Some(e);
    from_map(&mut app).unwrap();
    let m = app.ui.model3d.models.last().unwrap();
    let s = &m.solid;
    // 0.0002 of a degree is 21.8 m there, and 0.0001 of latitude 11.06 m.
    let [east, north] = degrees(11.50005);
    let (block, court, small) = (2e-4 * east * 1e-4 * north, 1e-4 * east * 4e-5 * north, 1e-4 * east * 1e-4 * north);
    let v = s.volume(&s.faces.keys().copied().collect()).unwrap_or_else(|| panic!("open: {s:?}"));
    assert!((v - ((block - court) * 6.0 + small * 3.0)).abs() < 0.5, "{v}");
    assert!((east - 109_100.0).abs() < 100.0 && (north - 110_620.0).abs() < 60.0 && m.origin.is_some());
}

#[test]
fn the_tab_draws_wide_and_narrow() {
    let mut app = RustGisApp::with_sample();
    let h = shown(RustGisApp::with_sample(), (500.0, 300.0));
    assert!(egui_kittest::kittest::Queryable::query_by_label(&h, "Empty Model").is_some());
    app.ui.model3d.add(Model { name: "House".into(), origin: None, solid: tools::house() });
    for w in [1100.0, 400.0] {
        let mut a = RustGisApp::with_sample();
        a.ui.model3d.add(app.ui.model3d.models[0].clone());
        let mut h = shown(a, (w, 700.0));
        h.run_steps(3);
        shot(&mut h, &format!("house{w}"));
        assert!(h.state().ui.model3d.drawn.as_ref().unwrap().lines.len() > 60);
        h.state_mut().ui.model3d.pick_all();
        h.state_mut().ui.model3d.tool = Tool::Scale;
        h.run_steps(3);
        shot(&mut h, &format!("scale{w}"));
    }
}
