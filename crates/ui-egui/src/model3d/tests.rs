use egui::PointerButton;
use egui_kittest::kittest::Queryable as _;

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
    &h.state().ui.model3d.model().unwrap().solid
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
    let id = *app.ui.model3d.model().unwrap().solid.faces.keys().next().unwrap();
    let up = app.ui.model3d.model().unwrap().solid.plane(id).unwrap().n[2];
    app.ui.model3d.models[0].solid.push(id, 3.0 * up);
    app.ui.model3d.version += 1;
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
    let st = &mut h.state_mut().ui.model3d;
    assert_eq!((st.picked.faces.len(), st.picked.edges.len()), (7, 15));
    assert!(view::about(st).contains("90.00 m³"), "{}", view::about(st));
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
    h.state_mut().ui.model3d.fit = true;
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
    app.ui.model3d.add(Model { name: "House".into(), solid: tools::house(), ..Model::default() });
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
    app.ui.model3d.add(Model { name: "House".into(), solid: tools::house(), ..Model::default() });
    for w in [1100.0, 400.0] {
        let mut a = RustGisApp::with_sample();
        a.ui.model3d.add(app.ui.model3d.models[0].clone());
        let mut h = shown(a, (w, 700.0));
        h.run_steps(3);
        shot(&mut h, &format!("house{w}"));
        assert!(h.state().ui.model3d.drawn.lines.len() > 60);
        h.state_mut().ui.model3d.pick_all();
        h.state_mut().ui.model3d.tool = Tool::Scale;
        h.run_steps(3);
        shot(&mut h, &format!("scale{w}"));
    }
}

#[test]
fn every_menu_of_the_bar_opens() {
    let mut h = house((900.0, 700.0));
    let p = pos2(450.0, 420.0);
    click(&mut h, p);
    h.state_mut().ui.model3d.cut = Some(Cut { axis: 1, at: 3.0, turned: false });
    for (name, shows) in [
        ("Choose a Material", "No Material"),
        ("Choose a Roof", "Khmer Tiered Roof"),
        ("Choose What to Insert", "Water Jar"),
        ("View", "Keep This View"),
        ("Sun", "Day"),
        ("Section", "From the Other Side"),
        ("Ground", "Place at the Map's Middle"),
        ("Send to ▾", "glTF (.glb)"),
    ] {
        h.get_by_label(name).click();
        h.run_steps(3);
        assert!(h.query_all_by_label_contains(shows).next().is_some(), "{name}");
        shot(&mut h, &format!("menu {}", name.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>()));
        if name == "Sun" {
            // It stays open while its light is set.
            h.get_by_label("Shadows").click();
            h.run_steps(3);
            h.get_by_label("Shadows").click();
            h.run_steps(3);
            assert!(h.state().ui.model3d.sun.is_some() && h.query_by_label("Shadows").is_some());
        }
        h.event(egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        h.run_steps(3);
    }
    // The other button's menu, on the roof.
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerMoved(p));
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: p,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run_steps(3);
    assert!(h.query_by_label("Make Unique").is_some());
    shot(&mut h, "menu context");
}

#[test]
fn a_pond_and_stairs_with_the_mouse() {
    let mut app = empty();
    app.ui.model3d.models[0].solid.draw_ring(&[[0.0, 0.0, 0.0], [20.0, 0.0, 0.0], [20.0, 12.0, 0.0], [0.0, 12.0, 0.0]]);
    app.ui.model3d.version += 1;
    let mut h = shown(app, (1100.0, 700.0));
    key(&mut h, Key::D);
    let p = screen(&h, [8.0, 5.0, 0.0]);
    click(&mut h, p);
    say(&mut h, "2,1.5");
    assert!((volume(&h) - 312.0).abs() < 1e-6, "{}", volume(&h));
    let said = h.state().ui.model3d.last.as_ref().unwrap().says().1;
    assert!(said.contains("312.0 m³"), "{said}");
    let s = above_ground(solid(&h));
    assert!(s.faces.len() == 1 && (s.area(*s.faces.keys().next().unwrap()) - 240.0).abs() < 1e-9);
    h.state_mut().ui.model3d.camera.far *= 1.6;
    key(&mut h, Key::J);
    let p = screen(&h, [-6.0, -2.0, 0.0]);
    click(&mut h, p);
    let p = screen(&h, [-2.0, -2.0, 0.0]);
    click(&mut h, p);
    say(&mut h, "2.4,1");
    let w = h.state_mut().ui.model3d.world();
    let hi = w.solid.bounds(&w.edges_of(&[0].into()).into_iter().flat_map(|e| [e.0, e.1]).collect()).unwrap()[1];
    assert!((hi[2] - 2.4).abs() < 1e-6, "{hi:?}");
    shot(&mut h, "pond");
}

/// A model opened in the tab with the sun out, looked at from the south-east.
fn house(size: (f32, f32)) -> Tab {
    let mut app = RustGisApp::with_sample();
    app.ui.model3d.add(Model { name: "House".into(), ..build::example() });
    app.ui.model3d.sun = Some(Hour { day: land::day_of(12, 28), hour: 15.0 });
    shown(app, size)
}

#[test]
fn the_example_is_lit_cut_walked_through_and_sent_out() {
    let mut h = house((1200.0, 760.0));
    shot(&mut h, "example");
    let parts = h.state().ui.model3d.model().unwrap().parts.len();
    assert!(parts > 20 && h.state().ui.model3d.model().unwrap().faces() > 800);
    // A floor plan: looked at from above, cut level.
    let st = &mut h.state_mut().ui.model3d;
    st.keep_view();
    st.cut = Some(Cut { axis: 2, at: 1.9, turned: false });
    (st.camera.round, st.camera.above, st.camera.flat, st.fit) = (-std::f64::consts::FRAC_PI_2, 1.2, false, true);
    shot(&mut h, "plan");
    let st = &mut h.state_mut().ui.model3d;
    st.keep_view();
    assert_eq!((st.model().unwrap().views.len(), st.model().unwrap().views[1].cut.is_some()), (2, true));
    // Back to the first by itself.
    st.fly(0, false);
    h.run_steps(10);
    let st = &mut h.state_mut().ui.model3d;
    assert!(st.flight.is_none() && st.cut.is_none() && (st.camera.above - 0.5).abs() < 1e-9);
    // Walking: on the ground, then up on the porch.
    st.set_tool(Tool::Walk);
    assert!((st.camera.target[2] - 1.6).abs() < 0.2 && !st.camera.flat, "{:?}", st.camera);
    st.camera = Camera { round: -std::f64::consts::FRAC_PI_2, above: 0.0, far: 0.5, flat: false, target: [3.2, -3.4, 1.6] };
    shot(&mut h, "walk");
    h.event(egui::Event::Key { key: Key::ArrowUp, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(8);
    let c = h.state().ui.model3d.camera;
    assert!(c.target[1] > -2.4 && (c.target[2] - 2.05).abs() < 0.1, "{c:?}");
    // And out: a picture, and to the map.
    let png = view::photo(&mut h.state_mut().ui.model3d, 600, 400).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    h.state_mut().ui.model3d.tool = Tool::Select;
    h.state_mut().run("edit.enable", json!({"on": false})).unwrap();
    to_map(h.state_mut()).unwrap();
    let c = &h.state().session.map().camera;
    assert!((c.pitch - 55.0).abs() < 0.1 && h.state().ui.doc_tabs.active.is_none());
    let app = h.state();
    let l = app.session.map().layers.iter().find(|l| l.name == "House 3D").unwrap();
    assert_eq!(l.dataset.features.len(), 1);
    let mesh = l.model.as_ref().unwrap().mesh.as_ref().unwrap();
    assert!(mesh.triangles > 1000 && (4.0..14.0).contains(&mesh.height), "{} {}", mesh.triangles, mesh.height);
}

#[test]
fn walls_a_roof_a_door_and_paint_with_the_mouse() {
    let mut h = shown(empty(), (1100.0, 700.0));
    key(&mut h, Key::W);
    // Four walls, the last closing on the first.
    let at = |h: &Tab, x: f64, y: f64| screen(h, [x, y, 0.0]);
    let p = at(&h, 2.0, 2.0);
    click(&mut h, p);
    for (x, y) in [(10.0, 2.0), (10.0, 8.0), (2.0, 8.0)] {
        let p = at(&h, x, y);
        click(&mut h, p);
    }
    shot(&mut h, "walls");
    let p = at(&h, 2.0, 2.0);
    click(&mut h, p);
    let near = |a: f64, b: f64, by: f64| (a - b).abs() < by;
    assert!(near(volume(&h), 28.0 * 0.2 * 3.0, 0.6), "{}", volume(&h));
    assert!(h.state().ui.model3d.act.is_none());
    // A roof over them, by a click on their top, then half as high again.
    h.state_mut().ui.model3d.top = Top::Hip;
    key(&mut h, Key::U);
    let p = screen(&h, [6.3, 2.0, 3.0]);
    click(&mut h, p);
    assert_eq!(h.state().ui.model3d.model().unwrap().parts.len(), 1);
    say(&mut h, "2.5,0.8");
    let w = h.state_mut().ui.model3d.world();
    let hi = w.solid.bounds(&w.solid.used()).unwrap()[1];
    assert!(near(hi[2], 3.0 + 0.14 + 2.5, 1e-6) && near(hi[0], 10.9, 0.05), "{hi:?}");
    // A door in the near wall, a little wider.
    key(&mut h, Key::I);
    let p = screen(&h, [4.0, 1.9, 1.2]);
    click(&mut h, p);
    say(&mut h, "1,2.1");
    let m = h.state().ui.model3d.model().unwrap();
    assert_eq!((m.parts.len(), m.designs[&m.parts[1].of].name.as_str()), (2, "Door"));
    assert!(near(volume(&h), 28.0 * 0.2 * 3.0 - 1.0 * 2.1 * 0.2, 0.6));
    // Bricks on the walls: with Shift on all of them.
    key(&mut h, Key::B);
    h.state_mut().ui.model3d.paint = stuff::named("Red Brick");
    let p = screen(&h, [8.0, 1.9, 1.0]);
    click(&mut h, p);
    let bricks = |h: &Tab| solid(h).faces.values().filter(|f| f.paint == stuff::named("Red Brick")).count();
    assert_eq!(bricks(&h), 1);
    shot(&mut h, "painted");
    // The door taken as one thing, copied with its place, and undone.
    key(&mut h, Key::Space);
    let p = screen(&h, [4.0, 1.92, 0.5]);
    click(&mut h, p);
    assert_eq!(h.state().ui.model3d.picked.parts.len(), 1, "{:?}", h.state().ui.model3d.picked);
    key(&mut h, Key::Delete);
    assert_eq!(h.state().ui.model3d.model().unwrap().parts.len(), 1);
    h.state_mut().ui.model3d.undo(false);
    assert_eq!(h.state().ui.model3d.model().unwrap().parts.len(), 2);
}

#[test]
fn a_group_is_changed_inside_wherever_it_stands() {
    let mut app = empty();
    let st = &mut app.ui.model3d;
    st.models[0].solid = tools::house();
    st.version += 1;
    st.pick_all();
    st.group();
    let of = st.picked.clone();
    assert_eq!((of.parts.len(), st.model().unwrap().solid.faces.len()), (1, 0));
    st.commit(&Act::Move { of, from: [0.0; 3], to: [16.0, 0.0, 0.0], copy: true, times: 1 });
    st.fit = true;
    let mut h = shown(app, (1100.0, 700.0));
    let p = screen(&h, [3.0, -0.6, 5.0]);
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(2);
    for _ in 0..2 {
        for pressed in [true, false] {
            let e = egui::Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            h.input_mut().events.push(e);
        }
    }
    h.run_steps(2);
    assert_eq!(h.state().ui.model3d.within, Some(0));
    // Its roof painted is painted on both.
    h.state_mut().ui.model3d.paint = stuff::named("Golden Tiles");
    key(&mut h, Key::B);
    click(&mut h, p);
    shot(&mut h, "within");
    key(&mut h, Key::Space);
    key(&mut h, Key::Escape);
    assert_eq!(h.state().ui.model3d.within, None);
    let w = h.state_mut().ui.model3d.world();
    assert_eq!(w.solid.faces.values().filter(|f| f.paint == stuff::named("Golden Tiles")).count(), 2);
}

#[test]
fn a_file_dropped_on_the_tab_stands_in_the_model() {
    let mut app = empty();
    crate::doctabs::open(&mut app, crate::doctabs::Doc::Model3d);
    assert!(takes(&app, "Chair.GLB") && !takes(&app, "a.csv"));
    let b = share::glb(&tools::house(), &[], "x", share::LINEAR);
    open_file(&mut app, "dir/My house.glb", &b).unwrap();
    let m = app.ui.model3d.model().unwrap();
    assert_eq!((m.parts.len(), m.designs[&0].name.as_str()), (1, "My house"));
    assert!(open_file(&mut app, "bad.glb", b"glTF").is_err());
}

#[test]
fn a_file_with_pictures_is_worked_on_part_by_part() {
    let mut app = empty();
    crate::doctabs::open(&mut app, crate::doctabs::Doc::Model3d);
    app.ui.model3d.models.clear();
    open_file(&mut app, "dir/Two.glb", &detail::tests::file()).unwrap();
    let st = &mut app.ui.model3d;
    assert_eq!((st.models.len(), st.model().unwrap().name.as_str(), st.picked.parts.len()), (1, "Two", 1));
    st.change(|m| {
        detail::take_apart(m, &[0].into());
    });
    st.set_tool(Tool::Select);
    let mut h = shown(app, (1100.0, 700.0));
    shot(&mut h, "looks");
    // A click takes the house it is on; another, moved, leaves the first where it is.
    let p = screen(&h, [43.0, -0.6, 5.0]);
    click(&mut h, p);
    let st = &h.state().ui.model3d;
    assert_eq!(st.picked.parts.len(), 1, "{:?}", st.picked);
    let k = *st.picked.parts.first().unwrap();
    assert!(st.model().unwrap().parts[k].place.at[0] > 30.0);
    key(&mut h, Key::M);
    click(&mut h, p);
    h.event(egui::Event::PointerMoved(p + vec2(0.0, 60.0)));
    h.run_steps(2);
    say(&mut h, "10");
    let m = h.state().ui.model3d.model().unwrap();
    let place = |k: usize| m.parts[k].place.at;
    assert!((dist(place(k), place(1 - k)) - 40.0).abs() > 1.0 && place(1 - k)[0] < 10.0);
    // Painted over: its roof, on that house alone; and as it came again.
    key(&mut h, Key::B);
    h.state_mut().ui.model3d.paint = stuff::named("Golden Tiles");
    let q = screen(&h, [3.0, -0.6, 5.0]);
    click(&mut h, q);
    let painted =
        |h: &Tab| h.state().ui.model3d.model().unwrap().designs.values().filter(|d| d.looks.iter().any(|l| !l.repaint.is_empty())).count();
    assert_eq!(painted(&h), 1);
    shot(&mut h, "looks painted");
    // Kept in the project, and there again.
    let app = h.state_mut();
    keep_in_project(app);
    let before = app.ui.model3d.model().unwrap().tidy();
    follow_project(app);
    assert!(before == *app.ui.model3d.model().unwrap());
    // The right button's menu makes faces of one.
    h.run_steps(3);
    let q = screen(&h, [3.0, -0.6, 5.0]);
    h.input_mut().events.push(egui::Event::PointerMoved(q));
    h.run_steps(2);
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: q,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run_steps(3);
    shot(&mut h, "looks menu");
    h.get_by_label("Make Faces of It").click();
    h.run_steps(3);
    let st = &h.state().ui.model3d;
    let k = st.within.expect("open to be changed");
    let m = st.model().unwrap();
    assert!(m.designs[&m.parts[k].of].solid.faces.len() > 20);
    shot(&mut h, "looks faces");
    // Out to files and the map.
    let (_, w) = whole(h.state()).unwrap();
    let b = share::glb(&w.solid, &w.looks, "x", share::LINEAR);
    assert!(share::scene(&b).unwrap().things[0].triangles.len() > 100);
    assert!(share::stl(&w.solid, &w.looks).len() > 84 + 50 * 100);
    to_map(h.state_mut()).unwrap();
    let l = h.state().session.map().layers.iter().find(|l| l.name == "Two 3D").unwrap();
    assert_eq!(l.dataset.features.len(), l.model.as_ref().unwrap().meshes.len());
}

#[test]
fn a_building_with_two_clicks() {
    let mut h = shown(empty(), (1100.0, 700.0));
    h.state_mut().ui.model3d.camera.far = 70.0;
    h.state_mut().ui.model3d.top = Top::Hip;
    key(&mut h, Key::N);
    let p = screen(&h, [-10.0, 0.0, 0.0]);
    click(&mut h, p);
    let p = screen(&h, [10.0, 0.0, 0.0]);
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(2);
    say(&mut h, "32,9");
    say(&mut h, "3s");
    let w = h.state_mut().ui.model3d.world();
    let [lo, hi] = w.bounds().unwrap();
    assert!((hi[0] - lo[0] - 33.2).abs() < 0.1 && hi[2] > 12.0 && lo[1] < 0.0 && hi[1] > 9.0, "{lo:?} {hi:?}");
    h.state_mut().ui.model3d.fit = true;
    h.state_mut().ui.model3d.sun = Some(Hour { day: 360, hour: 15.0 });
    h.state_mut().ui.model3d.picked.clear();
    shot(&mut h, "building");
}

#[test]
fn a_model_is_placed_turned_signed_and_stands_on_its_own_picture() {
    let mut app = RustGisApp::with_sample();
    app.ui.model3d.add(Model { name: "Test".into(), ..Model::default() });
    let st = &mut app.ui.model3d;
    let what = What::Building { from: [0.0; 3], to: [24.0, 0.0, 0.0], inward: [0.0, 1.0, 0.0], deep: 9.0, floors: 2, top: Top::Gable };
    st.change(|m| {
        m.origin = Some([10.0, 8.0]);
        build::build(m, None, &what);
    });
    let photo = land::take(&mut app, [10.0, 8.0], 50.0).unwrap();
    let n = photo.number();
    // The same ground, whatever the size of the map's window.
    app.session.view_size = (330.0, 575.0);
    assert_eq!(land::take(&mut app, [10.0, 8.0], 50.0).unwrap().number(), n);
    app.ui.model3d.change(|m| {
        (m.land, m.photo) = (Some(Land { half: 50.0, high: false, own: Some(n) }), Some(photo));
    });
    // The map is as it was, and all of it kept in the project.
    keep_in_project(&mut app);
    let before = app.ui.model3d.model().unwrap().tidy();
    follow_project(&mut app);
    assert!(before == *app.ui.model3d.model().unwrap() && before.land.unwrap().own == Some(n));
    let mut h = shown(app, (1100.0, 700.0));
    h.run_steps(3);
    assert!(h.state().ui.model3d.lands.here.is_some());
    // Asked for in the menu, it is taken in the tab's next frame, as one step to undo.
    let st = &mut h.state_mut().ui.model3d;
    let land = Land { half: 100.0, high: false, own: None };
    st.taking = Some(land::Taking { at: [10.0, 8.0], land, model: st.at, so_far: None, next: 0.0, until: 45.0 });
    h.run_steps(3);
    let st = &mut h.state_mut().ui.model3d;
    let l = st.model().unwrap().land.unwrap();
    assert!(st.taking.is_none() && l.half == 100.0 && l.own.is_some_and(|k| k == st.model().unwrap().photo.as_ref().unwrap().number()));
    st.undo(false);
    assert_eq!(st.model().unwrap().land.unwrap().own, Some(n));
    // A picture put in without a step of its own is seen without the view moving.
    h.run_steps(3);
    let seen = h.state().ui.model3d.version;
    h.state_mut().ui.model3d.models[0].land = Some(Land { half: 25.0, high: false, own: Some(n) });
    h.run_steps(3);
    assert!(h.state().ui.model3d.version > seen);
    h.state_mut().ui.model3d.models[0].land = Some(Land { half: 50.0, high: false, own: Some(n) });
    h.run_steps(3);
    // A sign over its rooms, on the wall that is clicked.
    let st = &mut h.state_mut().ui.model3d;
    st.sign.text = "High School".into();
    st.set_tool(Tool::Sign);
    let p = screen(&h, [12.0, 0.08, 4.6]);
    click(&mut h, p);
    let m = h.state().ui.model3d.model().unwrap();
    assert_eq!(m.parts.len(), 2);
    let at = m.parts[1].place;
    assert!((at.y[1] + 1.0).abs() < 1e-6 && at.at[1] < 0.1 && (at.at[2] - 4.3).abs() < 0.3, "{at:?}");
    shot(&mut h, "sign");
    // A quarter clockwise: what ran east runs south.
    h.state_mut().ui.model3d.turn_all(90.0);
    let [lo, hi] = h.state_mut().ui.model3d.world().bounds().unwrap();
    assert!(lo[1] < -24.0 && hi[1] < 1.0 && (at.at[0] - 12.0).abs() < 0.5, "{lo:?} {hi:?}");
    // Up its stairs, on foot.
    let mut m = Model::default();
    let what = What::Building { from: [0.0; 3], to: [24.0, 0.0, 0.0], inward: [0.0, 1.0, 0.0], deep: 9.0, floors: 2, top: Top::Gable };
    build::build(&mut m, None, &what);
    let w = m.world(None);
    let mut z = 0.45;
    for (x, y0, y1) in [(20.8, 2.0, 7.9), (22.9, 7.9, 1.0)] {
        for k in 0..=60 {
            z = view::floor(&w, None, [x, y0 + (y1 - y0) * f64::from(k) / 60.0, z + 1.6]);
        }
    }
    assert!((z - 4.05).abs() < 1e-6, "{z}");
}

#[test]
fn the_hologram_room_is_only_another_look() {
    let mut app = empty();
    let what = What::Building { from: [0.0; 3], to: [24.0, 0.0, 0.0], inward: [0.0, 1.0, 0.0], deep: 9.0, floors: 2, top: Top::Gable };
    app.ui.model3d.change(|m| build::build(m, None, &what));
    let before = app.ui.model3d.model().unwrap().clone();
    let mut h = shown(app, (1100.0, 700.0));
    h.get_by_label("Room").click();
    h.run_steps(3);
    let st = &h.state().ui.model3d;
    assert_eq!(st.room, Some(0.5));
    assert!(*st.model().unwrap() == before, "the model is as it was");
    // A pixel for each of the picture's, all of it filled; its colours part light, part not.
    let (shot, eye) = st.drawn.shot.as_ref().unwrap();
    assert!(shot.rgba.chunks(4).all(|c| c[3] == 255));
    let (w, g) = (&st.drawn.world, st.lands.here.as_ref().map(|h| &h.1));
    let r = room::Room::of(w, g, 0.5);
    assert!(!r.light([1.0, 4.0, 1.0]) && r.light([23.0, 4.0, 1.0]));
    assert!(shot.clear(eye, [12.0, -0.5, 5.0]).is_some() && r.sparks(0.0).count() > 100);
    self::shot(&mut h, "room");
    // What is within the table isn't seen through its side.
    let st = &mut h.state_mut().ui.model3d;
    (st.camera.above, st.camera.round) = (0.02, -std::f64::consts::FRAC_PI_2);
    h.run_steps(2);
    let st = &h.state().ui.model3d;
    let (shot, eye) = st.drawn.shot.as_ref().unwrap();
    assert!(shot.clear(eye, [12.0, 4.0, -1.0]).is_none() && shot.clear(eye, [12.0, -0.5, 5.0]).is_some());
    // As a picture too.
    let png = view::photo(&mut h.state_mut().ui.model3d, 640, 400).unwrap();
    assert!(png.len() > 10_000);
    h.get_by_label("Room").click();
    h.run_steps(3);
    assert!(h.state().ui.model3d.room.is_none());
}

#[test]
fn an_empty_picture_is_not_on_the_table() {
    let mut g = eye::Ground { half: 100.0, cloth: stuff::Cloth::new(200.0, 1, vec![[90, 120, 80]]), high: None, bare: None };
    assert!(!g.is_bare(0.0, 0.0));
    // (Its north-west quarter shows nothing.)
    g.bare = Some((2, vec![true, false, false, false]));
    assert!(g.is_bare(-50.0, 50.0) && !g.is_bare(50.0, 50.0) && !g.is_bare(-50.0, -50.0));
    // All of a ground with nothing on it is on the table; under a model, what is about it.
    let mut m = Model::default();
    assert!((room::Room::of(&m.world(None), Some(&g), 0.0).glass()[1][0] - 100.0).abs() < 5.0);
    let what = What::Building { from: [0.0; 3], to: [24.0, 0.0, 0.0], inward: [0.0, 1.0, 0.0], deep: 9.0, floors: 2, top: Top::Hip };
    build::build(&mut m, None, &what);
    let r = room::Room::of(&m.world(None), Some(&g), 0.0);
    assert!(r.glass()[1][0] < 60.0 && !r.light([24.0, 4.0, 1.0]) && r.sparks(1.0).count() < 60);
    // Hills are all on it, however small what stands there is; and no more of them than the table.
    let n = 33;
    let z = (0..n * n).map(|i| (i % n) as f32 * 6.0 - 96.0 + 9.0 * ((i / n) as f32).sin()).collect();
    (g.high, g.bare) = (Some((n, z)), None);
    let w = m.world(None);
    let r = room::Room::of(&w, Some(&g), 0.0);
    assert!((r.glass()[1][0] - 100.0).abs() < 5.0);
    let mut c = Camera { round: -1.15, above: 0.34, ..Camera::default() };
    c.fit(r.shown(), 300.0, 200.0);
    let eye = c.over(300.0, 200.0);
    let paint = |_: u32, p: u32| (p, None);
    let look = |_: &detail::Seen| None;
    let mut s = eye::Shot::take(
        &eye::Scene { solid: &w.solid, paint: &paint, ground: Some(&g), sun: None, bounds: w.bounds(), looks: &w.looks, look: &look },
        &eye,
    );
    let level = eye::Ground { high: None, half: 100.0, cloth: stuff::Cloth::new(200.0, 1, vec![[90, 120, 80]]), bare: None };
    // (On the table of the level ground the hills reach past, all past it goes.)
    room::Room::of(&w, Some(&level), 0.0).dress(&mut s, &eye, Some(&g));
    let mut some = false;
    for (x, y) in (0..300).flat_map(|x| (0..200).map(move |y| (x, y))) {
        if let Some(p) = s.place(&eye, x, y).filter(|_| s.is_land(x, y)) {
            some = true;
            assert!(p[0] < 60.0 && p[1] < 60.0 && p[0] > -40.0, "{p:?}");
        }
    }
    assert!(some);
}
