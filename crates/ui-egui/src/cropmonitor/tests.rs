use egui_kittest::kittest::Queryable;

use super::*;

const SQUARE: [[f64; 2]; 5] = [[104.9, 11.5], [104.902, 11.5], [104.902, 11.502], [104.9, 11.502], [104.9, 11.5]];

fn backup() -> Vec<u8> {
    json!({"app": "srae-monitor", "version": 1, "exported": "2026-12-01T00:00:00Z",
        "fields": [{"id": "f1", "name": "ស្រែធំ", "crop": "rice_wet", "sowing": "2026-06-15", "harvest": "", "owner": "Sok",
            "geometry": {"type": "Polygon", "coordinates": [SQUARE]}, "areaM2": 48_000.0,
            "admin": {"en": "Prey Sa", "den": "Dangkao", "pen": "Phnom Penh"}}],
        "notes": [{"id": "n1", "fieldId": "f1", "lat": 11.501, "lng": 104.901, "date": "2026-07-01", "cat": "pest", "text": "Hoppers"}],
        "settings": {}})
    .to_string()
    .into_bytes()
}

#[test]
fn a_backup_of_the_web_app_becomes_layers() {
    let mut app = RustGisApp::with_sample();
    app.open_bytes("srae-monitor-backup-2026-12-01.json", &backup()).unwrap();
    let st = &app.ui.crops;
    let f = &st.fields[0];
    assert_eq!((st.fields.len(), f.name.as_str(), f.kind.map(|c| c.id)), (1, "ស្រែធំ", Some("rice_wet")));
    assert_eq!(f.sowing.map(civil).as_deref(), Some("2026-06-15"));
    assert!((f.area_ha - 4.82).abs() < 0.05, "{}", f.area_ha);
    let layer = st.kept.layer.clone();
    let l = app.session.map().layer_by_name(&layer).unwrap();
    let place = l.dataset.field_index("location").unwrap();
    assert_eq!(l.dataset.value(0, place).to_string(), "Prey Sa, Dangkao, Phnom Penh");
    let notes = app.session.map().layer_by_name("Scouting").unwrap();
    assert_eq!(notes.dataset.features.len(), 1);
    // Opened again, nothing is there twice.
    app.open_bytes("backup.json", &backup()).unwrap();
    assert_eq!(app.ui.crops.fields.len(), 1);
}

#[test]
fn readings_stay_with_the_project_and_a_ripe_crop_is_no_warning() {
    let mut app = RustGisApp::with_sample();
    open_backup(&mut app, &backup()).unwrap();
    let f = app.ui.crops.fields[0].clone();
    let at = |v: f64| Reading { clear: 1.0, mean: vec![Some(v); 7], low: vec![Some(v); 7], high: vec![Some(v); 7], ..Reading::default() };
    let dates = app.ui.crops.kept.readings.entry(f.key.clone()).or_default();
    dates.insert("2026-08-20".into(), at(0.8));
    dates.insert("2026-08-25".into(), at(0.6));
    dates.insert("2026-08-27".into(), Reading { clear: 0.2, ..Reading::default() });
    let day = |d: &str| day_of(d).unwrap();
    let (last, change, warn) = standing(&app.ui.crops.kept, &f, day("2026-09-01"));
    assert_eq!(last, Some((day("2026-08-25"), 0.6)));
    assert!((change.unwrap() + 0.2).abs() < 1e-9 && warn);
    let dates = app.ui.crops.kept.readings.get_mut(&f.key).unwrap();
    dates.insert("2026-10-10".into(), at(0.5));
    dates.insert("2026-10-15".into(), at(0.3));
    assert!(!standing(&app.ui.crops.kept, &f, day("2026-10-20")).2, "it ripens");
    let was = app.ui.crops.kept.clone();
    keep_in_project(&mut app);
    app.ui.crops = State::default();
    follow_project(&mut app);
    assert_eq!(app.ui.crops.kept, was);
    let (heads, rows) = table(&was, &f);
    assert_eq!((heads.len(), rows.len()), (9, 4));
}

#[test]
fn a_field_drawn_is_named_and_measured() {
    let mut app = RustGisApp::with_sample();
    assert!(field_layer(&mut app));
    follow(&mut app);
    let layer = app.ui.crops.kept.layer.clone();
    let g = json!({"type": "Polygon", "coordinates": [SQUARE]});
    app.run("edit.addFeature", json!({"layer": layer, "geometry": g})).unwrap();
    follow(&mut app);
    let l = app.session.map().layer_by_name(&layer).unwrap();
    let v = |n: &str| l.dataset.value(0, l.dataset.field_index(n).unwrap()).to_string();
    assert_eq!(v("name"), "Field 1");
    assert!(v("area_ha").starts_with("4.8") && v("location").ends_with("Phnom Penh"), "{} {}", v("area_ha"), v("location"));
    set(&mut app, 0, "sowing", json!("2026-07-01"));
    follow(&mut app);
    assert_eq!(app.ui.crops.fields[0].sowing.map(civil).as_deref(), Some("2026-07-01"));
}

#[test]
fn the_tab_draws_wide_and_narrow() {
    for w in [1000.0, 380.0] {
        let mut app = RustGisApp::with_sample();
        let plain = String::from_utf8(backup()).unwrap().replace("ស្រែធំ", "Field 7");
        open_backup(&mut app, plain.as_bytes()).unwrap();
        let mut fonts = false;
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(w, 700.0)).build_ui_state(
            move |ui, app: &mut RustGisApp| {
                if !fonts {
                    crate::theme::install_fonts(ui.ctx(), &[], None);
                    fonts = true;
                    return;
                }
                show(app, ui);
            },
            app,
        );
        h.run_steps(4);
        let f = {
            let c = &h.state().ui.crops;
            c.fields.iter().find(|f| Some(&f.key) == c.picked.as_ref()).expect("a field").clone()
        };
        let today = crate::plan::today();
        let from = f.sowing.filter(|s| *s <= today && *s > today - 700).unwrap_or(today - 90);
        let days = (from..today + 14).map(|d| weather::Day {
            day: d,
            high: Some(31.0 + (d % 5) as f64),
            low: Some(22.0 + (d % 3) as f64),
            rain: Some(if d % 6 == 0 { 24.0 } else { (d % 4) as f64 * 0.4 }),
            thirst: Some(4.2),
        });
        let weather = weather::Weather { days: days.collect(), moisture: vec![(today, 0.31)] };
        let top = soil::Ground { clay: 33.0, sand: 38.0, ph: Some(4.9), carbon: Some(9.0), nitrogen: Some(1.1), holding: Some(12.0) };
        let s = soil::Soil { top, under: Some(soil::Ground { clay: 41.0, ..top }), kind: "Grey hydromorphics".to_string() };
        let c = &mut h.state_mut().ui.crops;
        c.weather.push(weather::Asked::come((f.key.clone(), from), weather));
        c.kept.soils.insert(f.key.clone(), s);
        for (page, says) in [("Weather", "Rain, next 7 days"), ("Soil", "What to do")] {
            h.get_by_label(page).click();
            h.run_steps(3);
            assert!(h.query_all_by_label(says).next().is_some(), "{page}");
            if let Ok(dir) = std::env::var("CROP_SHOTS") {
                h.render().unwrap().save(format!("{dir}/{page}{w}.png")).unwrap();
            }
            // The bar while tracing: its slider ends before the tab does.
            h.state_mut().ui.crops.trace.on = true;
            h.run_steps(3);
            let slider = h.get_by_role_and_label(egui::Role::Slider, "Tolerance").rect();
            assert!(slider.right() < w as f32 - 60.0, "{slider:?} of {w}");
            if let Ok(dir) = std::env::var("CROP_SHOTS") {
                h.render().unwrap().save(format!("{dir}/Trace{w}.png")).unwrap();
            }
        }
    }
}
