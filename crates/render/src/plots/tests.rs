use super::*;

/// A layer of 240 points with a region, a kind, numbers that go together, a date and flows.
fn sample() -> Layer {
    let regions = ["North", "South", "East", "West", "Centre"];
    let kinds = ["rice", "cassava", "maize", "rubber"];
    let towns = ["Phnom Penh", "Siem Reap", "Battambang", "Kampot", "Kratie", "Pursat", "Takeo", "Kep"];
    let mut feats = Vec::new();
    for i in 0..240u32 {
        let t = f64::from(i);
        let region = regions[(i as usize * 7) % 5];
        let kind = kinds[(i as usize * 3) % 4];
        let area = 20.0 + (t * 0.37).sin() * 15.0 + f64::from(i % 17) * 2.0 + if region == "North" { 12.0 } else { 0.0 };
        let yield_t = area * 0.11 + (t * 1.3).cos() * 1.5 + 2.0;
        let rain = 900.0 + (t * 0.21).cos() * 300.0 + f64::from(i % 5) * 40.0;
        let pop = 1000.0 + f64::from(i % 23) * 400.0;
        let day = 18_000 + (i % 60) * 7;
        let (y, m, d) = (2019 + day / 365 % 6, 1 + day / 31 % 12, 1 + day % 28);
        feats.push(format!(
            r#"{{"type":"Feature","geometry":{{"type":"Point","coordinates":[{x},{yv}]}},"properties":{{"name":"Site {i}","region":"{region}","kind":"{kind}","area":{area},"yield":{yield_t},"rain":{rain},"pop":{pop},"date":"{y}-{m:02}-{d:02}","from":"{from}","to":"{to}"}}}}"#,
            x = 104.0 + t * 0.01,
            yv = 12.0 + (t * 0.3).sin(),
            from = towns[i as usize % 8],
            to = towns[(i as usize * 5 + 3) % 8],
        ));
    }
    let text = format!(r#"{{"type":"FeatureCollection","features":[{}]}}"#, feats.join(","));
    let (ds, _) = rustgis_data::io::read_geojson(&text, "Sites").unwrap();
    Layer::new(1, ds)
}

fn spec_for(kind: PlotKind) -> PlotSpec {
    let mut s = PlotSpec::new(kind);
    let set = |v: &str| Some(v.to_string());
    for &(role, _, ty) in kind.roles() {
        match role {
            Role::X => {
                s.x = if ty == '@' {
                    set("region")
                } else if matches!(
                    kind,
                    PlotKind::Line | PlotKind::Area | PlotKind::StackedArea | PlotKind::Stream | PlotKind::Calendar | PlotKind::Horizon
                ) {
                    set("date")
                } else {
                    set("area")
                }
            }
            Role::Y => s.y = if ty == '@' { set("kind") } else { set("yield") },
            Role::Group => s.group = set(if kind == PlotKind::EdgeBundling { "region" } else { "kind" }),
            Role::Size => s.size = set("pop"),
            Role::Value => s.value = set("area"),
            Role::Label => s.label = set("name"),
            Role::Source => s.source = set("from"),
            Role::Target => s.target = set("to"),
            Role::Fields => s.fields = vec!["area".into(), "yield".into(), "rain".into(), "pop".into()],
        }
    }
    if kind == PlotKind::Table {
        s.fields = vec!["name".into(), "region".into(), "area".into(), "yield".into()];
    }
    if matches!(kind, PlotKind::Line | PlotKind::Area | PlotKind::Ridgeline | PlotKind::Treemap | PlotKind::CirclePacking)
        && kind != PlotKind::Ridgeline
    {
        s.group = if matches!(kind, PlotKind::Treemap | PlotKind::CirclePacking) { Some("region".into()) } else { None };
        if matches!(kind, PlotKind::Treemap | PlotKind::CirclePacking) {
            s.x = Some("kind".into());
        }
    }
    s
}

#[test]
fn every_kind_is_described_and_parses_back() {
    assert_eq!(PlotKind::all().count(), 50);
    for k in PlotKind::all() {
        assert_eq!(PlotKind::parse(k.id()), Some(k));
        assert!(!k.what().is_empty() && FAMILIES.contains(&k.family()));
    }
    assert_eq!(PlotKind::parse("time series"), Some(PlotKind::Line));
}

#[test]
fn every_kind_draws_the_sample_and_differs_from_a_blank() {
    let layer = sample();
    let mut sheet = tiny_skia::Pixmap::new(6 * 360, 9 * 260).unwrap();
    sheet.fill(tiny_skia::Color::WHITE);
    for (i, k) in PlotKind::all().enumerate() {
        let spec = spec_for(k);
        let (pm, notes) = picture(&layer, &spec, 360.0, 260.0, 1.0).unwrap_or_else(|e| panic!("{}: {e}", k.id()));
        let ground = pm.pixels()[0];
        assert!(pm.pixels().iter().filter(|p| **p != ground).count() > 2000, "{} draws something", k.id());
        assert!(notes.rows == 240, "{}", k.id());
        sheet.draw_pixmap(
            (i % 6) as i32 * 360,
            (i / 6) as i32 * 260,
            pm.as_ref(),
            &tiny_skia::PixmapPaint::default(),
            tiny_skia::Transform::identity(),
            None,
        );
    }
    if let Ok(path) = std::env::var("KHGIS_PLOT_SHEET") {
        sheet.save_png(path).unwrap();
    }
}

#[test]
fn a_chart_says_what_it_lacks() {
    let layer = sample();
    let mut s = PlotSpec::new(PlotKind::Scatter);
    s.x = Some("area".into());
    assert!(picture(&layer, &s, 300.0, 200.0, 1.0).unwrap_err().contains("y"));
    s.y = Some("region".into());
    assert!(picture(&layer, &s, 300.0, 200.0, 1.0).unwrap_err().contains("numeric"));
    s.y = Some("nowhere".into());
    assert!(picture(&layer, &s, 300.0, 200.0, 1.0).unwrap_err().contains("no field"));
    // Categories past the most are gathered, and said so.
    let mut s = PlotSpec::new(PlotKind::Bar);
    s.x = Some("name".into());
    s.most = 10;
    let (_, notes) = picture(&layer, &s, 300.0, 200.0, 1.0).unwrap();
    assert_eq!(notes.gathered, 231);
}

#[test]
fn statistics_hold() {
    let mut v = vec![1.0, 2.0, 3.0, 4.0, 100.0];
    let (box5, out) = stats::five(&mut v).unwrap();
    assert_eq!(box5[2], 3.0);
    assert_eq!(out, vec![100.0]);
    assert_eq!(Stat::Median.of(&mut [3.0, 1.0, 2.0]), Some(2.0));
    assert_eq!(stats::ticks(0.0, 10.0, 5), vec![0.0, 2.0, 4.0, 6.0, 8.0, 10.0]);
    let merges = stats::cluster(&[vec![0.0], vec![0.1], vec![5.0], vec![5.2]]);
    assert_eq!(merges.len(), 3);
    assert_eq!(stats::leaf_order(4, &merges).len(), 4);
    assert_eq!(draw::date_text(0.0), "1970-01-01");
}
