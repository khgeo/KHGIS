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
                    PlotKind::Line
                        | PlotKind::Area
                        | PlotKind::StackedArea
                        | PlotKind::Stream
                        | PlotKind::Calendar
                        | PlotKind::Horizon
                        | PlotKind::Gantt
                        | PlotKind::Ribbon3d
                        | PlotKind::Area3d
                ) {
                    set("date")
                } else {
                    set("area")
                }
            }
            Role::Y if kind == PlotKind::Gantt => s.y = set("date"),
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
    assert_eq!(PlotKind::all().count(), 69);
    for k in PlotKind::all() {
        assert_eq!(PlotKind::parse(k.id()), Some(k));
        assert!(!k.what().is_empty() && FAMILIES.contains(&k.family()));
    }
    assert_eq!(PlotKind::parse("time series"), Some(PlotKind::Line));
}

#[test]
fn every_kind_draws_the_sample_and_differs_from_a_blank() {
    let layer = sample();
    let mut sheet = tiny_skia::Pixmap::new(6 * 360, 11 * 260).unwrap();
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

#[test]
fn a_3d_chart_turns_and_reads_places_without_fields_for_them() {
    let layer = sample();
    for k in PlotKind::all().filter(|k| k.is_3d()) {
        let mut pictures = Vec::new();
        for (turn, tilt) in [(35.0, 28.0), (140.0, 28.0), (215.0, 60.0), (305.0, 10.0), (0.0, 90.0)] {
            let spec = PlotSpec { turn, tilt, ..spec_for(k) };
            let (pm, _) = picture(&layer, &spec, 360.0, 260.0, 1.0).unwrap_or_else(|e| panic!("{} at {turn}: {e}", k.id()));
            pictures.push(pm.take());
        }
        pictures.sort();
        pictures.dedup();
        assert_eq!(pictures.len(), 5, "{} looks different from each side", k.id());
    }
    let mut s = PlotSpec::new(PlotKind::Surface3d);
    s.value = Some("rain".into());
    picture(&layer, &s, 360.0, 260.0, 1.0).unwrap();
    // A table has no places.
    let mut table = sample();
    let n = table.dataset.features.len();
    for i in 0..n {
        table.dataset.features.set_geometry(i, None);
    }
    assert!(picture(&table, &s, 360.0, 260.0, 1.0).unwrap_err().contains("x and y"));
    let mut s = PlotSpec::new(PlotKind::Function3d);
    s.formula = "2x".into();
    assert!(picture(&layer, &s, 360.0, 260.0, 1.0).unwrap_err().contains("2*x"));
}

/// Every 3D chart larger, to be looked at.
#[test]
fn the_3d_charts_on_a_sheet() {
    let Ok(path) = std::env::var("KHGIS_PLOT_SHEET_3D") else { return };
    let layer = sample();
    let kinds: Vec<PlotKind> = PlotKind::all().filter(|k| k.is_3d()).collect();
    let mut sheet = tiny_skia::Pixmap::new(3 * 640, 6 * 440).unwrap();
    for (i, k) in kinds.iter().enumerate() {
        let (pm, _) = picture(&layer, &spec_for(*k), 480.0, 330.0, 4.0 / 3.0).unwrap();
        let (x, y) = ((i % 3) as i32 * 640, (i / 3) as i32 * 440);
        sheet.draw_pixmap(x, y, pm.as_ref(), &tiny_skia::PixmapPaint::default(), tiny_skia::Transform::identity(), None);
    }
    sheet.save_png(path).unwrap();
}

/// Student's t, a line's R² and p, and the whiskers, against SciPy's answers.
#[test]
fn the_statistics_written_on_charts_are_right() {
    for (df, t) in [(1.0, 12.7062), (10.0, 2.2281), (30.0, 2.0423), (200.0, 1.9719)] {
        assert!((stats::t_within(0.95, df) - t).abs() < 1e-3, "{df}: {}", stats::t_within(0.95, df));
        assert!((stats::t_beyond(t, df) - 0.05).abs() < 1e-4);
    }
    // scipy.stats.linregress of x = 1..8.
    let y = [2.1, 3.9, 6.2, 7.8, 10.1, 12.2, 13.8, 16.1];
    let pairs: Vec<(f64, f64)> = y.iter().enumerate().map(|(i, y)| (i as f64 + 1.0, *y)).collect();
    let f = stats::fit(&pairs).unwrap();
    assert!(
        (f.slope - 1.997_619).abs() < 1e-5
            && (f.at_0 - 0.035_714).abs() < 1e-5
            && (f.r2 - 0.998_839).abs() < 1e-5
            && (f.p / 4.888_934e-10 - 1.0).abs() < 1e-3,
        "{f:?}"
    );
    let noisy = [(1.0, 2.0), (2.0, 1.0), (3.0, 4.0), (4.0, 3.0), (5.0, 5.0)];
    let f = stats::fit(&noisy).unwrap();
    assert!((f.r2 - 0.64).abs() < 1e-9 && (f.p - 0.104_088).abs() < 1e-5, "{f:?}");
    let v = [4.0, 5.0, 6.0, 7.0, 8.0];
    assert!((Whisker::Sd.of(&v).unwrap() - 1.581_139).abs() < 1e-5);
    assert!((Whisker::Se.of(&v).unwrap() - 0.5f64.sqrt()).abs() < 1e-5);
    assert!((Whisker::Ci.of(&v).unwrap() - 1.963_243).abs() < 1e-4);
    assert_eq!(Whisker::Ci.of(&[1.0]), None);
    assert_eq!(
        (stats::figures(0.112_34), stats::figures(-1240.4), stats::p_text(0.0004)),
        ("0.112".into(), "−1240".into(), "p < 0.001".into())
    );
}

/// Every chart as a journal has it: white to its edges, without a title, saying what it is of.
#[test]
fn the_charts_for_a_paper() {
    let layer = sample();
    let mut sheet = tiny_skia::Pixmap::new(6 * 360, 11 * 260).unwrap();
    sheet.fill(tiny_skia::Color::WHITE);
    for (i, k) in PlotKind::all().enumerate() {
        let mut spec = PlotSpec { paper: true, title: Some("never drawn".into()), ..spec_for(k) };
        if matches!(k, PlotKind::Bar | PlotKind::GroupedBar | PlotKind::Line) {
            (spec.stat, spec.whisker) = (Stat::Mean, Whisker::Ci);
            spec.y_name = Some("Area (ha)".into());
        }
        let (pm, notes) = picture(&layer, &spec, 360.0, 260.0, 1.0).unwrap_or_else(|e| panic!("{}: {e}", k.id()));
        let white = |x: u32, y: u32| pm.pixel(x, y).is_some_and(|p| p.red() > 250 && p.green() > 250 && p.blue() > 250);
        assert!([(0, 0), (359, 0), (0, 259), (359, 259)].iter().all(|p| white(p.0, p.1)), "{}", k.id());
        assert!(k == PlotKind::Function3d || notes.words[0].starts_with("n = "), "{}: {:?}", k.id(), notes.words);
        if spec.whisker != Whisker::None {
            assert!(notes.words.iter().any(|w| w.contains("95% confidence interval")), "{:?}", notes.words);
        }
        let at = tiny_skia::Transform::identity();
        sheet.draw_pixmap((i % 6) as i32 * 360, (i / 6) as i32 * 260, pm.as_ref(), &Default::default(), at, None);
    }
    if let Ok(path) = std::env::var("KHGIS_PLOT_SHEET_PAPER") {
        sheet.save_png(path).unwrap();
    }
}

/// A chart's files: as wide as asked, saying how many dots an inch they are.
#[test]
fn a_chart_is_written_as_a_journal_takes_it() {
    let layer = sample();
    let spec = PlotSpec { paper: true, ..spec_for(PlotKind::Scatter) };
    let dir = std::env::var_os("KHGIS_CHART_FILES").map(std::path::PathBuf::from);
    for f in file::Format::ALL {
        let b = file::file(&layer, &spec, (85.0, 0.72), f, 600.0).unwrap();
        let starts: &[u8] = match f {
            file::Format::Png => b"\x89PNG",
            file::Format::Tiff => b"II*\0",
            file::Format::Pdf => b"%PDF",
            file::Format::Svg => b"<?xml",
        };
        assert!(b.starts_with(starts), "{f:?}");
        if f == file::Format::Png {
            let pm = tiny_skia::Pixmap::decode_png(&b).unwrap();
            assert_eq!(pm.width(), 2008);
        }
        if let Some(d) = &dir {
            std::fs::write(d.join(format!("chart.{}", f.ending())), &b).unwrap();
        }
    }
    assert!(file::file(&layer, &spec, (600.0, 5.0), file::Format::Png, 1200.0).is_err());
}

#[test]
fn years_and_months_keep_their_order() {
    let m = |l: &[&str]| l.iter().enumerate().map(|(i, n)| (n.to_string(), 100.0 - i as f64)).collect::<Vec<_>>();
    let names = |m: &[(String, f64)]| m.iter().map(|c| c.0.clone()).collect::<Vec<_>>();
    let mut y = m(&["2025", "2021", "2023"]);
    Order::Auto.arrange(&mut y, &[]);
    assert_eq!(names(&y), ["2021", "2023", "2025"]);
    let mut y = m(&["Mar", "Jan", "Other"]);
    Order::Auto.arrange(&mut y, &["Jan".into(), "Mar".into()]);
    assert_eq!(names(&y), ["Jan", "Mar", "Other"]);
    let mut c = m(&["Paddy", "Forest", "2 rivers"]);
    Order::Auto.arrange(&mut c, &[]);
    assert_eq!(names(&c), ["Paddy", "Forest", "2 rivers"], "largest first");
    Order::Given.arrange(&mut c, &["Forest".into(), "2 rivers".into(), "Paddy".into()]);
    assert_eq!(names(&c), ["Forest", "2 rivers", "Paddy"]);
    Order::Name.arrange(&mut c, &[]);
    assert_eq!(names(&c), ["2 rivers", "Forest", "Paddy"]);
}

#[test]
fn a_flowchart_stands_in_steps_and_takes_a_loop() {
    let rows = [
        ("Sentinel-2\n10 m, 2021 to 2025", "VCI\ngreenness, 0 to 1", "Data"),
        ("Landsat 8/9\nsurface temperature", "TCI\nheat, 0 to 1", "Data"),
        ("CHIRPS\nrain since 2000", "Weight\nrank correlation with the rain", "Data"),
        ("VCI\ngreenness, 0 to 1", "dVHI", "Index"),
        ("TCI\nheat, 0 to 1", "dVHI", "Index"),
        ("Weight\nrank correlation with the rain", "dVHI", "Index"),
        ("dVHI", "Survey\n123 families", "Result"),
        ("Survey\n123 families", "Weight\nrank correlation with the rain", "Check"),
    ];
    let feats: Vec<String> = rows
        .iter()
        .map(|(a, b, g)| {
            let v = serde_json::json!({"type": "Feature", "geometry": null, "properties": {"from": a, "to": b, "kind": g}});
            v.to_string()
        })
        .collect();
    let text = format!(r#"{{"type":"FeatureCollection","features":[{}]}}"#, feats.join(","));
    let (ds, _) = rustgis_data::io::read_geojson(&text, "Steps").unwrap();
    let layer = Layer::new(1, ds);
    let mut spec = PlotSpec::new(PlotKind::Flowchart);
    (spec.source, spec.target, spec.group) = (Some("from".into()), Some("to".into()), Some("kind".into()));
    spec.title = Some(String::new());
    let (wide, _) = picture(&layer, &spec, 640.0, 300.0, 2.0).unwrap();
    let (tall, _) = picture(&layer, &spec, 300.0, 520.0, 2.0).unwrap();
    assert!(wide.data() != tall.data());
    if let Ok(path) = std::env::var("KHGIS_PLOT_SHEET_FLOW") {
        wide.save_png(format!("{path}-wide.png")).unwrap();
        tall.save_png(format!("{path}-tall.png")).unwrap();
    }
}
