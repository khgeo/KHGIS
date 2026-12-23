//! The phone GIS lab's Map Gallery: the map types of the Cartography book (khgeo.github.io/
//! cartography) to practise. For each, the data is loaded for the study area in one tap (the 2008
//! census, built in; OpenStreetMap's roads, water, villages, schools and health facilities; the
//! Copernicus elevation model); then the student makes the map, step by step, choosing the fields,
//! classes and colours in Symbols, Labels and Layout, or in a small form for the kinds Symbols
//! doesn't draw. Check My Map says what is done and what isn't; Show the Answer (for a teacher, or
//! to compare) makes it as the lesson does.

use egui::{RichText, Ui};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::phonelabs::{chips, heading, note};

/// How long built-in data still downloading in the browser is waited for, in seconds.
const WAIT: f64 = 120.0;

/// What a map needs, and how it is drawn from it.
struct Recipe {
    title: &'static str,
    /// The book's lesson it comes from.
    lesson: &'static str,
    what: &'static str,
    /// Census layers: (level, field mapped).
    census: &'static [(&'static str, &'static str)],
    /// OpenStreetMap themes (Cambodia Data's ids).
    themes: &'static [&'static str],
    dem: bool,
    make: fn(&mut RustGisApp, &Got) -> Result<String, String>,
}

/// The layers a map's data came as.
struct Got {
    census: Vec<String>,
    themes: Vec<(&'static str, String)>,
    dem: Option<String>,
}

impl Got {
    fn census(&self, k: usize) -> Result<&str, String> {
        self.census.get(k).map(String::as_str).ok_or_else(|| tl!("The census data didn't load.").to_string())
    }
    fn theme(&self, id: &str) -> Result<&str, String> {
        self.themes
            .iter()
            .find(|t| t.0 == id)
            .map(|t| t.1.as_str())
            .ok_or_else(|| crate::i18n::fmt("No {theme} came for the study area.", &[("theme", id)]))
    }
}

/// A map being made: its recipe, what has loaded, and since when it waits.
#[derive(Clone, Debug, Default)]
struct Pending {
    recipe: usize,
    census: Vec<String>,
    /// Cambodia Data's download started (OpenStreetMap, elevation).
    asked: bool,
    since: Option<f64>,
    /// When the census was last asked (waiting for the browser's download).
    tried: f64,
    /// Drawn as the lesson draws it (Show the Answer), not only loaded.
    answer: bool,
}

/// The gallery's choice, the data or answer under way, and its forms' choices.
#[derive(Default)]
pub struct Gallery {
    pub pick: usize,
    pending: Option<Pending>,
    /// Check My Map's last answer: (done, what) for each thing the map needs.
    checked: Option<(usize, Vec<(bool, &'static str)>)>,
    form: FormState,
}

/// What the forms are set to: the layer, the fields and the options the student chose.
#[derive(Default)]
struct FormState {
    layer: String,
    fields: Vec<String>,
    field2: String,
    bars: bool,
    per_dot: String,
    contiguous: bool,
    to: String,
    interval: f64,
}

fn run(app: &mut RustGisApp, id: &str, p: Value) -> Result<Value, String> {
    app.run(id, p)
}

fn graduated(app: &mut RustGisApp, layer: &str, field: &str, method: &str, ramp: &str, classes: u64) -> Result<(), String> {
    run(
        app,
        "layer.symbology",
        json!({"layer": layer, "type": "graduated", "field": field, "classes": classes, "method": method, "ramp": ramp}),
    )?;
    Ok(())
}

fn lang() -> &'static str {
    crate::khdata::lang()
}

const RECIPES: &[Recipe] = &[
    Recipe {
        title: "Reference map",
        lesson: "Lessons 1 and 14",
        what: "What is where: roads, rivers, villages, schools and health facilities of the study area, on an A4 layout with title, legend, scale and north arrow.",
        census: &[],
        themes: &["roads", "water", "places", "schools", "health"],
        dem: false,
        make: |app, got| {
            for (_, l) in &got.themes {
                let _ = run(app, "layer.autoStyle", json!({"layer": l, "lang": lang()}));
            }
            run(app, "khgis.autoLayout", json!({"lang": lang()}))?;
            Ok(tl!("A reference map, laid out on A4: see it in Layout.").to_string())
        },
    },
    Recipe {
        title: "Choropleth: population density",
        lesson: "Lesson 9",
        what: "Persons per km² of each commune (a rate, so areas of any size compare), in 5 classes by natural breaks.",
        census: &[("commune", "DENSITY")],
        themes: &[],
        dem: false,
        make: |app, got| {
            graduated(app, got.census(0)?, "DENSITY", "naturalBreaks", "Ember", 5)?;
            Ok(tl!("Density in 5 classes: try other methods and colours in Symbols (Lesson 7).").to_string())
        },
    },
    Recipe {
        title: "Diverging colours: literacy",
        lesson: "Lesson 8",
        what: "Literacy (15 and over) of each commune above and below the average, in standard deviations: two colours diverging from a light middle.",
        census: &[("commune", "T_LIT15")],
        themes: &[],
        dem: false,
        make: |app, got| {
            graduated(app, got.census(0)?, "T_LIT15", "standardDeviation", "Diverging", 5)?;
            Ok(tl!("Literacy above and below the average.").to_string())
        },
    },
    Recipe {
        title: "Qualitative colours: districts",
        lesson: "Lesson 8",
        what: "Each commune coloured by its district: kinds, not amounts, so colours of equal strength.",
        census: &[("commune", "DENSITY")],
        themes: &[],
        dem: false,
        make: |app, got| {
            run(app, "layer.symbology", json!({"layer": got.census(0)?, "type": "unique", "field": "DIST_NAME"}))?;
            Ok(tl!("Communes by district.").to_string())
        },
    },
    Recipe {
        title: "Proportional circles: villages",
        lesson: "Lesson 10",
        what: "Each village's population as a circle whose area grows with it: counts at places.",
        census: &[("village", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            run(app, "layer.symbology", json!({"layer": got.census(0)?, "type": "proportional", "field": "TOTPOP"}))?;
            Ok(tl!("Village population as circles.").to_string())
        },
    },
    Recipe {
        title: "Dot density: where people live",
        lesson: "Lesson 10",
        what: "One dot for so many people, placed at random inside each commune: crowded places look crowded.",
        census: &[("commune", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let l = got.census(0)?;
            let v = run(app, "layer.dotDensity", json!({"layer": l, "field": "TOTPOP"}))?;
            let _ = run(app, "layer.noFill", json!({"layer": l}));
            let _ = run(app, "layer.outline", json!({"layer": l, "color": "#64748B", "width": 0.6}));
            let per = v.get("perDot").and_then(Value::as_f64).unwrap_or(0.0);
            Ok(crate::i18n::fmt("Dot density: 1 dot = {n} people.", &[("n", &format!("{per:.0}"))]))
        },
    },
    Recipe {
        title: "Count and rate together",
        lesson: "Lesson 9",
        what: "Density (a rate) in colour under the villages' population (counts) as circles: each drawn the way it reads right.",
        census: &[("commune", "DENSITY"), ("village", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            graduated(app, got.census(0)?, "DENSITY", "quantile", "Greys", 5)?;
            run(app, "layer.symbology", json!({"layer": got.census(1)?, "type": "proportional", "field": "TOTPOP"}))?;
            Ok(tl!("Rate in colour, counts in circles.").to_string())
        },
    },
    Recipe {
        title: "Pie charts: men and women",
        lesson: "Lessons 10 and 12",
        what: "A pie on each commune, its size growing with the population, its slices the men and women.",
        census: &[("commune", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let l = got.census(0)?;
            run(app, "layer.symbology", json!({"layer": l, "type": "single"}))?;
            let _ = run(app, "layer.color", json!({"layer": l, "color": "#F1F5F9"}));
            let fields = json!([{"field": "MALES", "color": "#2563EB"}, {"field": "FEMALES", "color": "#DB2777"}]);
            run(app, "layer.diagram", json!({"layer": l, "kind": "pie", "fields": fields, "size": {"from": 5, "to": 26}}))?;
            Ok(tl!("Pies of men and women on each commune.").to_string())
        },
    },
    Recipe {
        title: "Bar charts: literacy of women and men",
        lesson: "Lesson 12",
        what: "Two bars on each commune: the literacy of women and of men, side by side.",
        census: &[("commune", "T_LIT15")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let l = got.census(0)?;
            run(app, "layer.symbology", json!({"layer": l, "type": "single"}))?;
            let _ = run(app, "layer.color", json!({"layer": l, "color": "#F8FAFC"}));
            let fields = json!([{"field": "F_LIT15", "color": "#DB2777"}, {"field": "M_LIT15", "color": "#2563EB"}]);
            run(app, "layer.diagram", json!({"layer": l, "kind": "bar", "fields": fields, "size": 22}))?;
            Ok(tl!("Bars of women's and men's literacy.").to_string())
        },
    },
    Recipe {
        title: "Bivariate: density and literacy",
        lesson: "Lesson 12",
        what: "Two variables in one colour grid of 3 × 3: where crowded communes read more or less.",
        census: &[("commune", "DENSITY")],
        themes: &[],
        dem: false,
        make: |app, got| {
            run(app, "layer.bivariate", json!({"layer": got.census(0)?, "field1": "DENSITY", "field2": "T_LIT15", "classes": 3}))?;
            Ok(tl!("A bivariate map: its legend is added in Layout (Bivariate Legend).").to_string())
        },
    },
    Recipe {
        title: "Dorling cartogram: population",
        lesson: "Lesson 10",
        what: "Each commune as a circle sized by its population, pushed apart so none overlap, coloured by density.",
        census: &[("commune", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let l = got.census(0)?;
            let v = run(app, "layer.cartogram", json!({"layer": l, "field": "TOTPOP", "kind": "dorling"}))?;
            let out = v.get("layer").and_then(Value::as_str).unwrap_or_default().to_string();
            graduated(app, &out, "DENSITY", "quantile", "Ember", 5)?;
            let _ = run(app, "layer.visibility", json!({"layer": l, "visible": false}));
            Ok(tl!("A Dorling cartogram: circles sized by population, coloured by density.").to_string())
        },
    },
    Recipe {
        title: "Cartogram: communes resized by population",
        lesson: "Lesson 10",
        what: "The communes themselves grown and shrunk until each one's area matches its population, their borders still shared.",
        census: &[("commune", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let l = got.census(0)?;
            let v = run(app, "layer.cartogram", json!({"layer": l, "field": "TOTPOP", "kind": "contiguous"}))?;
            let out = v.get("layer").and_then(Value::as_str).unwrap_or_default().to_string();
            graduated(app, &out, "DENSITY", "quantile", "Ember", 5)?;
            let _ = run(app, "layer.visibility", json!({"layer": l, "visible": false}));
            Ok(tl!("A cartogram: each commune's area now its population.").to_string())
        },
    },
    Recipe {
        title: "Heat map: where people live",
        lesson: "Lesson 11",
        what: "The villages' population spread into a smooth surface (kernel density): dense places glow.",
        census: &[("village", "TOTPOP")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let out = tl!("Population heat").to_string();
            run(app, "gp.run", json!({"tool": "kernelDensity", "params": {"input": got.census(0)?, "field": "TOTPOP", "output": out}}))?;
            let _ = run(app, "raster.symbology", json!({"layer": out, "type": "stretch", "ramp": "Inferno"}));
            let _ = run(app, "layer.transparency", json!({"layer": out, "value": 25}));
            Ok(tl!("A heat map of the population.").to_string())
        },
    },
    Recipe {
        title: "Isolines: literacy surface",
        lesson: "Lesson 11",
        what: "Literacy at the communes' centres interpolated into a surface (IDW), with isolines every 5 %.",
        census: &[("commune", "T_LIT15")],
        themes: &[],
        dem: false,
        make: |app, got| {
            let pts = tl!("Commune centres").to_string();
            let surf = tl!("Literacy surface").to_string();
            run(app, "gp.run", json!({"tool": "featureToPoint", "params": {"input": got.census(0)?, "output": pts}}))?;
            run(app, "gp.run", json!({"tool": "idwInterpolation", "params": {"input": pts, "field": "T_LIT15", "output": surf}}))?;
            let _ = run(app, "raster.symbology", json!({"layer": surf, "type": "stretch", "ramp": "Viridis"}));
            let _ = run(app, "raster.contours", json!({"layer": surf, "interval": 5}));
            Ok(tl!("A literacy surface with isolines every 5 %.").to_string())
        },
    },
    Recipe {
        title: "Shaded relief and contours",
        lesson: "Lessons 5 and 11",
        what: "The land's shape: the elevation model as hills lit from the north-west, with contour lines.",
        census: &[],
        themes: &[],
        dem: true,
        make: |app, got| {
            let dem = got.dem.clone().ok_or_else(|| tl!("No elevation model came for the study area.").to_string())?;
            run(app, "raster.symbology", json!({"layer": dem, "type": "shadedRelief"}))?;
            let _ = run(app, "raster.contours", json!({"layer": dem, "interval": 20}));
            Ok(tl!("Shaded relief with contours every 20 m.").to_string())
        },
    },
    Recipe {
        title: "Topographic map",
        lesson: "Lesson 5",
        what: "Roads, water, villages, schools, pagodas and relief drawn as a topographic sheet draws them, with a UTM grid.",
        census: &[],
        themes: &["roads", "water", "places", "schools", "health", "worship"],
        dem: true,
        make: |app, got| {
            if let Some(dem) = &got.dem {
                let _ = run(app, "raster.symbology", json!({"layer": dem, "type": "shadedRelief"}));
                let _ = run(app, "raster.contours", json!({"layer": dem, "interval": 20}));
            }
            run(app, "map.topoStyle", json!({"lang": lang()}))?;
            let _ = run(app, "map.graticule", json!({"on": true, "type": "utm"}));
            Ok(tl!("A topographic map with a UTM grid.").to_string())
        },
    },
    Recipe {
        title: "The globe",
        lesson: "Lesson 2",
        what: "The Earth as a globe, with its latitudes and longitudes, the Equator and the tropics. Tap it again for the flat map.",
        census: &[],
        themes: &[],
        dem: false,
        make: |app, _| {
            if app.session.map().projection.is_globe() {
                run(app, "map.projection", json!({"type": "mercator"}))?;
                return Ok(tl!("The flat map again.").to_string());
            }
            run(app, "map.graticule", json!({"on": true, "type": "degrees"}))?;
            run(app, "map.viewMode", json!({"mode": "global"}))?;
            Ok(tl!("The globe: drag to turn it, pinch to zoom.").to_string())
        },
    },
    Recipe {
        title: "Grid and graticule",
        lesson: "Lesson 2",
        what: "Latitude and longitude lines over the map, then the UTM zone 48 grid: the two ways a place is given.",
        census: &[],
        themes: &[],
        dem: false,
        make: |app, _| {
            run(app, "map.graticule", json!({"on": true, "type": "degrees", "onTop": true}))?;
            Ok(tl!("A graticule of latitude and longitude; the Topographic map adds the UTM grid.").to_string())
        },
    },
    Recipe {
        title: "Flow map: trips to health care",
        lesson: "Lesson 12",
        what: "A line from each village to its nearest health facility, as wide as the village's population: the desire lines of a health network.",
        census: &[("village", "TOTPOP")],
        themes: &["health"],
        dem: false,
        make: |app, got| {
            let name = tl!("Trips to health care").to_string();
            let p = json!({"origins": got.census(0)?, "destinations": got.theme("health")?, "value": "TOTPOP", "name": name});
            let v = run(app, "layer.flowLines", p)?;
            let n = v.get("lines").and_then(Value::as_u64).unwrap_or(0);
            Ok(crate::i18n::fmt("{n} flow lines, as wide as each village's population.", &[("n", &n.to_string())]))
        },
    },
    Recipe {
        title: "Service areas: reaching health care",
        lesson: "Lesson 12",
        what: "How far along the roads each health facility reaches: within 1, 3 and 5 km.",
        census: &[],
        themes: &["roads", "health"],
        dem: false,
        make: |app, got| {
            let out = tl!("Health care reach").to_string();
            let p = json!({"network": got.theme("roads")?, "facilities": got.theme("health")?, "breaks": "1, 3, 5", "units": "Kilometers", "output": out});
            run(app, "gp.run", json!({"tool": "serviceArea", "params": p}))?;
            let _ = run(app, "layer.transparency", json!({"layer": out, "value": 35}));
            Ok(tl!("Areas within 1, 3 and 5 km of a health facility.").to_string())
        },
    },
];

/// The layer of a Cambodia Data theme (named "<theme> · <area>"), if loaded.
fn theme_layer(app: &RustGisApp, id: &str) -> Option<String> {
    let names = crate::khdata::theme_names(id)?;
    app.session.map().layers.iter().rev().map(|l| l.name.clone()).find(|n| n.starts_with(&names.0) || n.starts_with(&names.1))
}

/// The elevation model Cambodia Data loaded, if any.
fn dem_layer(app: &RustGisApp) -> Option<String> {
    app.session
        .map()
        .layers
        .iter()
        .rev()
        .filter(|l| l.is_raster())
        .map(|l| l.name.clone())
        .find(|n| n.contains("Elevation") || n.contains("រយៈកម្ពស់"))
}

/// The Map Gallery step: a map type picked, its data loaded, its steps done by the student, then
/// checked.
pub fn step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    note(ui, tl!("Practise the map types of the Cartography book: load the data, make the map yourself step by step, then check it."));
    let items: Vec<(usize, &str)> = RECIPES.iter().enumerate().map(|(i, r)| (i, tl!(r.title))).collect();
    let current = app.ui.phone.gis.maps.pick.min(RECIPES.len() - 1);
    if let Some(i) = chips(ui, &items, current, false) {
        app.ui.phone.gis.maps.pick = i;
        app.ui.phone.gis.maps.checked = None;
    }
    let pick = app.ui.phone.gis.maps.pick;
    let Some(r) = RECIPES.get(pick) else { return };
    let Some(practice) = PRACTICE.get(pick) else { return };
    heading(ui, tl!(r.title));
    ui.label(RichText::new(tl!(r.lesson)).size(11.5).color(t.text_dim));
    note(ui, tl!(r.what));
    let busy = app.ui.phone.gis.maps.pending.is_some();
    // 1. The data.
    let mut needs: Vec<String> = Vec::new();
    if !r.census.is_empty() {
        needs.push(tl!("the 2008 census").to_string());
    }
    if !r.themes.is_empty() {
        needs.push(tl!("OpenStreetMap data").to_string());
    }
    if r.dem {
        needs.push(tl!("the elevation model").to_string());
    }
    let mut n = 0;
    let mut numbered = |ui: &mut Ui, text: &str| {
        n += 1;
        ui.label(RichText::new(format!("{}. {text}", crate::phonelabs::numerals(&n.to_string()))).size(12.5));
    };
    if !needs.is_empty() {
        numbered(ui, &crate::i18n::fmt("Load the data: {what}.", &[("what", &needs.join(", "))]));
        if ui.add_enabled(!busy, egui::Button::new(tl!("Load the Data")).min_size(egui::Vec2::new(150.0, 34.0))).clicked() {
            start(app, pick, false);
        }
    }
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(tl!("Loading…")).size(12.0));
        });
    }
    // 2. The student's steps.
    for (what, go) in practice.steps {
        numbered(ui, tl!(what));
        match go {
            Go::Read => {}
            Go::Step(step, label) => {
                if ui.button(tl!(label)).clicked() {
                    app.ui.phone.gis.step = *step;
                    if let Some(l) = data_layer(app, r) {
                        app.ui.phone.carto.layer = l;
                    }
                }
            }
            Go::Tool(id) => {
                if let Some(spec) = rustgis_engine::analysis::tool(id)
                    && ui.button(crate::i18n::fmt("Open Tool: {tool}", &[("tool", tl!(spec.name))])).clicked()
                {
                    app.gp.open(Some(spec.id), &app.session);
                    app.ui.phone.gis.step = 2;
                }
            }
            Go::Form(form) => form_ui(app, ui, *form),
        }
    }
    // 3. The check.
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.add(egui::Button::new(RichText::new(tl!("Check My Map")).strong()).min_size(egui::Vec2::new(150.0, 36.0))).clicked() {
            let list = (practice.check)(app);
            app.ui.phone.gis.maps.checked = Some((pick, list));
        }
        if ui
            .add_enabled(!busy, egui::Button::new(RichText::new(tl!("Show the Answer")).size(11.5)))
            .on_hover_text(tl!("Makes the map as the lesson does: for a teacher, or to compare with yours"))
            .clicked()
        {
            start(app, pick, true);
        }
    });
    if let Some((k, list)) = &app.ui.phone.gis.maps.checked
        && *k == pick
    {
        let done = list.iter().filter(|c| c.0).count();
        for (ok, what) in list {
            let (mark, c) = if *ok { ("✓", t.green) } else { ("✗", t.red) };
            ui.label(RichText::new(format!("{mark} {}", tl!(what))).size(12.0).color(c));
        }
        let text = if done == list.len() {
            tl!("Well done: the map has everything. Now finish it in 8 Layout.").to_string()
        } else {
            crate::i18n::fmt("{d} of {n} done.", &[("d", &done.to_string()), ("n", &list.len().to_string())])
        };
        ui.label(RichText::new(text).size(12.0).strong());
    }
}

/// The layer the recipe's data came as, for the Symbols step to open on.
fn data_layer(app: &RustGisApp, r: &Recipe) -> Option<String> {
    let names: Vec<String> = app.session.map().layers.iter().rev().map(|l| l.name.clone()).collect();
    if let Some((level, _)) = r.census.first() {
        let words = match *level {
            "village" => ["Villages", "ភូមិ"],
            "district" => ["Districts", "ស្រុក"],
            "province" => ["Provinces", "ខេត្ត"],
            _ => ["Communes", "ឃុំ"],
        };
        return names.into_iter().find(|n| (n.contains("Census") || n.contains("ជំរឿន")) && words.iter().any(|w| n.contains(w)));
    }
    r.themes.first().and_then(|t| theme_layer(app, t)).or_else(|| if r.dem { dem_layer(app) } else { None })
}

fn say(app: &mut RustGisApp, ok: bool, text: String) {
    app.ui.phone.gis.log.push((ok, text));
}

fn start(app: &mut RustGisApp, recipe: usize, answer: bool) {
    let Some(r) = RECIPES.get(recipe) else { return };
    if r.census.iter().any(|c| c.0 == "village") && app.ui.rslab.province.is_empty() {
        return say(app, false, tl!("Village maps need a province, district or commune as the study area (in 1 Data).").to_string());
    }
    if (!r.themes.is_empty() || r.dem) && crate::rslab::area(app).is_err() {
        return say(app, false, tl!("Choose the study area first, in 1 Data.").to_string());
    }
    app.ui.phone.gis.maps.pending = Some(Pending { recipe, answer, ..Pending::default() });
}

/// Moves the map under way on: the census asked (again while the browser downloads it), the
/// downloads started and waited for, then the map drawn.
pub fn poll(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(mut p) = app.ui.phone.gis.maps.pending.clone() else { return };
    let Some(r) = RECIPES.get(p.recipe) else {
        app.ui.phone.gis.maps.pending = None;
        return;
    };
    let now = ctx.input(|i| i.time);
    let since = *p.since.get_or_insert(now);
    ctx.request_repaint_after(std::time::Duration::from_millis(400));
    // The census, one layer at a time.
    if let Some((level, field)) = r.census.get(p.census.len()) {
        if now - p.tried < 0.5 && p.tried > 0.0 {
            app.ui.phone.gis.maps.pending = Some(p);
            return;
        }
        p.tried = now;
        let province = app.ui.rslab.province.clone();
        let mut q = json!({"level": level, "field": field, "lang": lang()});
        if !province.is_empty() {
            q["province"] = json!(province);
        }
        let ran = match crate::khdata::built_in_ready("khgis.census", &q) {
            // Still downloading: asked again in a moment, without an error.
            Ok(false) => Err("downloading".to_string()),
            Ok(true) => app.run("khgis.census", q),
            Err(e) => Err(e),
        };
        match ran {
            Ok(v) => {
                let name = v.get("layer").and_then(Value::as_str).unwrap_or_default().to_string();
                p.census.push(name);
            }
            Err(e) if e.contains("downloading") && now - since < WAIT => {}
            Err(e) => {
                app.ui.phone.gis.maps.pending = None;
                return say(app, false, e);
            }
        }
        app.ui.phone.gis.maps.pending = Some(p);
        return;
    }
    // OpenStreetMap and the elevation model, through Cambodia Data, when not on the map yet.
    let missing = r.themes.iter().any(|t| theme_layer(app, t).is_none()) || (r.dem && dem_layer(app).is_none());
    if missing && !p.asked {
        p.asked = true;
        let ids = crate::khdata::theme_ids();
        app.ui.khdata.themes = ids.iter().map(|id| r.themes.contains(id)).collect();
        app.ui.khdata.dem = r.dem;
        if let Err(e) = crate::khdata::load_study_area(app) {
            app.ui.phone.gis.maps.pending = None;
            return say(app, false, e);
        }
        app.ui.phone.gis.maps.pending = Some(p);
        return;
    }
    if missing && crate::khdata::busy(app) {
        app.ui.phone.gis.maps.pending = Some(p);
        return;
    }
    app.ui.phone.gis.maps.pending = None;
    let got = Got {
        census: p.census.clone(),
        themes: r.themes.iter().filter_map(|t| Some((*t, theme_layer(app, t)?))).collect(),
        dem: dem_layer(app),
    };
    if !p.answer {
        if let Some(l) = got.census.first().or_else(|| got.themes.first().map(|t| &t.1)).or(got.dem.as_ref()) {
            let _ = app.run("layer.zoomTo", json!({"layer": l}));
        }
        app.map.invalidate();
        return say(app, true, tl!("The data is loaded: now make the map, step by step.").to_string());
    }
    match (r.make)(app, &got) {
        Ok(text) => {
            if let Some(l) = got.census.first().or_else(|| got.themes.first().map(|t| &t.1)) {
                let _ = app.run("layer.zoomTo", json!({"layer": l}));
            }
            app.map.invalidate();
            say(app, true, text);
        }
        Err(e) => say(app, false, e),
    }
}

// ----------------------------------------------------------------------------- the practice

use rustgis_engine::data::GeometryType;
use rustgis_engine::map::symbology::{ClassMethod, Renderer};
use rustgis_engine::map::{DiagramKind, Layer, RasterRenderer};

/// Where a step is done: by reading, in a step of the lab (its number and the button's words),
/// in a tool's form, or in one of the gallery's small forms.
#[derive(Clone, Copy)]
enum Go {
    Read,
    Step(usize, &'static str),
    Tool(&'static str),
    Form(Form),
}

/// The gallery's small forms, for the kinds of map Symbols doesn't draw.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Form {
    Charts,
    Bivariate,
    Dots,
    Cartogram,
    Flows,
    Contours,
    Grid,
    Topo,
}

const SYMBOLS: Go = Go::Step(4, "Open 6 Symbols");
const LABELS: Go = Go::Step(5, "Open 7 Labels");
const LAYOUT: Go = Go::Step(6, "Open 8 Layout");

/// A map type's practice: its steps, and what Check My Map looks for.
struct Practice {
    steps: &'static [(&'static str, Go)],
    check: fn(&RustGisApp) -> Vec<(bool, &'static str)>,
}

fn layers(app: &RustGisApp) -> impl DoubleEndedIterator<Item = &Layer> {
    app.session.map().layers.iter().filter(|l| !l.graphics)
}

fn has_field(l: &Layer, field: &str) -> bool {
    l.dataset.fields.iter().any(|f| f.name.eq_ignore_ascii_case(field))
}

/// A layer drawn in graduated colours of `field`: its classes and method.
fn graduated_on(app: &RustGisApp, field: &str) -> Option<(usize, ClassMethod)> {
    layers(app).find_map(|l| match &l.renderer {
        Renderer::Graduated { field: f, symbols, method, .. } if f.eq_ignore_ascii_case(field) => Some((symbols.len(), *method)),
        _ => None,
    })
}

fn unique_on(app: &RustGisApp, fields: &[&str]) -> bool {
    layers(app).any(
        |l| matches!(&l.renderer, Renderer::Unique { field, expression: None, .. } if fields.iter().any(|x| field.eq_ignore_ascii_case(x))),
    )
}

fn proportional_on(app: &RustGisApp, field: &str) -> bool {
    layers(app).any(|l| matches!(&l.renderer, Renderer::Proportional { field: f, .. } if f.eq_ignore_ascii_case(field)))
}

/// A layer with charts of `kind`: how many fields they show.
fn charts(app: &RustGisApp, kind: DiagramKind) -> Option<usize> {
    layers(app).find_map(|l| l.diagram.as_ref().filter(|d| d.kind == kind).map(|d| d.categories.len()))
}

fn bivariate(app: &RustGisApp) -> bool {
    layers(app).any(|l| matches!(&l.renderer, Renderer::Unique { expression: Some(_), classes, .. } if classes.len() >= 4))
}

fn named(app: &RustGisApp, kind: GeometryType, words: &[&str]) -> bool {
    layers(app)
        .any(|l| !l.is_raster() && l.geometry_type() == kind && words.iter().any(|w| l.name.to_lowercase().contains(&w.to_lowercase())))
}

fn lines_with(app: &RustGisApp, fields: &[&str]) -> bool {
    layers(app).any(|l| !l.is_raster() && l.geometry_type() == GeometryType::Polyline && fields.iter().all(|f| has_field(l, f)))
}

fn a_raster(app: &RustGisApp, pred: impl Fn(&Layer) -> bool) -> bool {
    layers(app).any(|l| l.is_raster() && pred(l))
}

fn relief(app: &RustGisApp) -> bool {
    a_raster(app, |l| l.raster.as_ref().is_some_and(|r| matches!(r.style.renderer, RasterRenderer::ShadedRelief { .. })))
}

fn contours(app: &RustGisApp) -> bool {
    named(app, GeometryType::Polyline, &["contour", "isoline", "ខ្សែ"])
}

fn laid_out(app: &RustGisApp) -> bool {
    app.session.project.layouts.iter().any(|l| l.elements.len() >= 3)
}

fn has_theme(app: &RustGisApp, id: &str) -> bool {
    theme_layer(app, id).is_some()
}

/// The practices, in the order of `RECIPES`.
const PRACTICE: &[Practice] = &[
    // Reference map.
    Practice {
        steps: &[
            ("Give each layer a symbol that looks like what it is: blue water, red and orange roads, black dots for villages.", SYMBOLS),
            ("Label the villages with their names.", LABELS),
            ("Make an A4 layout with a title, the legend, a scale bar and a north arrow.", LAYOUT),
        ],
        check: |app| {
            vec![
                (has_theme(app, "roads") && has_theme(app, "water") && has_theme(app, "places"), "Roads, water and villages on the map"),
                (layers(app).any(|l| l.labels.enabled), "A layer labelled"),
                (laid_out(app), "A layout with its parts"),
            ]
        },
    },
    // Choropleth.
    Practice {
        steps: &[
            ("Pick the communes layer; draw it as Graduated colours of DENSITY.", SYMBOLS),
            (
                "Choose 5 classes and a method (natural breaks, then try quantile and equal interval: which tells the truth best?).",
                Go::Read,
            ),
            ("Choose a sequential colour ramp: light for low, dark for high.", Go::Read),
            ("Lay it out with a title that says the rate and its unit (persons per km²).", LAYOUT),
        ],
        check: |app| {
            let g = graduated_on(app, "DENSITY");
            vec![
                (g.is_some(), "Graduated colours of DENSITY"),
                (g.is_some_and(|(c, _)| (4..=7).contains(&c)), "4 to 7 classes"),
                (laid_out(app), "A layout with its parts"),
            ]
        },
    },
    // Diverging.
    Practice {
        steps: &[
            ("Draw the communes as Graduated colours of T_LIT15 (literacy, 15 and over).", SYMBOLS),
            ("Choose the method Standard deviation: classes above and below the average.", Go::Read),
            ("Choose a diverging ramp: two colours with a light middle at the average.", Go::Read),
        ],
        check: |app| {
            let g = graduated_on(app, "T_LIT15");
            vec![
                (g.is_some(), "Graduated colours of T_LIT15"),
                (g.is_some_and(|(_, m)| m == ClassMethod::StandardDeviation), "The Standard deviation method"),
            ]
        },
    },
    // Qualitative.
    Practice {
        steps: &[
            ("Draw the communes as Unique values of their district (DIST_NAME).", SYMBOLS),
            ("Choose colours of equal strength: kinds, not amounts.", Go::Read),
            ("Label the communes with COMM_NAME, small.", LABELS),
        ],
        check: |app| vec![(unique_on(app, &["DIST_NAME", "DIST_NAME_KH", "DIST_CODE"]), "Unique values of the district")],
    },
    // Proportional circles.
    Practice {
        steps: &[
            ("Draw the villages as Proportional circles of TOTPOP.", SYMBOLS),
            ("Look: do the biggest circles hide the small? Give them a thin outline.", Go::Read),
        ],
        check: |app| vec![(proportional_on(app, "TOTPOP"), "Proportional circles of TOTPOP")],
    },
    // Dot density.
    Practice {
        steps: &[
            (
                "Pick the communes and the field TOTPOP; choose how many people one dot stands for (or leave it for the app).",
                Go::Form(Form::Dots),
            ),
            ("Draw the communes with no fill and a grey outline, so the dots show.", SYMBOLS),
        ],
        check: |app| {
            vec![(
                named(app, GeometryType::Point, &["1 dot", "១ ចំណុច"])
                    || layers(app).any(|l| has_field(l, "unit") && l.geometry_type() == GeometryType::Point),
                "A layer of dots",
            )]
        },
    },
    // Count and rate.
    Practice {
        steps: &[
            ("Draw the communes as Graduated colours of DENSITY, in greys (the rate).", SYMBOLS),
            ("Draw the villages as Proportional circles of TOTPOP (the counts).", SYMBOLS),
            ("Why not circles of density, or colours of population? Say it in your own words.", Go::Read),
        ],
        check: |app| {
            vec![(graduated_on(app, "DENSITY").is_some(), "The rate in colours"), (proportional_on(app, "TOTPOP"), "The counts in circles")]
        },
    },
    // Pies.
    Practice {
        steps: &[
            ("Pick the communes; choose Pie, then MALES and FEMALES; set the size to grow with the total.", Go::Form(Form::Charts)),
            ("Draw the communes in a light single colour, so the pies stand out.", SYMBOLS),
        ],
        check: |app| vec![(charts(app, DiagramKind::Pie).is_some_and(|n| n >= 2), "Pie charts of two fields or more")],
    },
    // Bars.
    Practice {
        steps: &[
            ("Pick the communes; choose Bars, then F_LIT15 and M_LIT15.", Go::Form(Form::Charts)),
            ("Where is the gap between women and men widest?", Go::Read),
        ],
        check: |app| vec![(charts(app, DiagramKind::Bar).is_some_and(|n| n >= 2), "Bar charts of two fields or more")],
    },
    // Bivariate.
    Practice {
        steps: &[
            ("Pick the communes; choose DENSITY and T_LIT15 as the two variables.", Go::Form(Form::Bivariate)),
            ("In 8 Layout add the Bivariate Legend: the 3 × 3 colour grid.", LAYOUT),
        ],
        check: |app| vec![(bivariate(app), "A bivariate colour grid"), (laid_out(app), "A layout with its parts")],
    },
    // Dorling.
    Practice {
        steps: &[
            ("Pick the communes, the field TOTPOP and Dorling circles.", Go::Form(Form::Cartogram)),
            ("Draw the circles as Graduated colours of DENSITY; hide the communes.", SYMBOLS),
        ],
        check: |app| {
            vec![
                (named(app, GeometryType::Polygon, &["Dorling"]), "Dorling circles"),
                (
                    layers(app).any(|l| l.name.contains("Dorling") && matches!(l.renderer, Renderer::Graduated { .. })),
                    "The circles in graduated colours",
                ),
            ]
        },
    },
    // Contiguous cartogram.
    Practice {
        steps: &[
            ("Pick the communes, the field TOTPOP and Contiguous.", Go::Form(Form::Cartogram)),
            ("Draw the cartogram as Graduated colours of DENSITY; hide the communes.", SYMBOLS),
            ("Which communes grew, and which shrank? Why?", Go::Read),
        ],
        check: |app| {
            vec![
                (layers(app).any(|l| l.name.starts_with("Cartogram") && l.geometry_type() == GeometryType::Polygon), "A cartogram"),
                (
                    layers(app).any(|l| l.name.starts_with("Cartogram") && matches!(l.renderer, Renderer::Graduated { .. })),
                    "The cartogram in graduated colours",
                ),
            ]
        },
    },
    // Heat map.
    Practice {
        steps: &[
            ("Open Kernel Density: the villages as the input, TOTPOP as the weight.", Go::Tool("kernelDensity")),
            ("Draw the new raster with a warm colour ramp; make it a little transparent.", SYMBOLS),
        ],
        check: |app| {
            vec![(
                a_raster(app, |l| {
                    let n = l.name.to_lowercase();
                    n.contains("density") || n.contains("kernel") || n.contains("heat")
                }),
                "A density raster",
            )]
        },
    },
    // Isolines.
    Practice {
        steps: &[
            ("Turn the communes into points at their centres (Feature to Point).", Go::Tool("featureToPoint")),
            ("Interpolate T_LIT15 from the points (IDW).", Go::Tool("idwInterpolation")),
            ("Draw isolines on the surface, every 5 (%).", Go::Form(Form::Contours)),
        ],
        check: |app| {
            vec![
                (
                    a_raster(app, |l| l.name.to_lowercase().contains("idw") || l.name.to_lowercase().contains("interpol")),
                    "An interpolated surface",
                ),
                (contours(app), "Isolines"),
            ]
        },
    },
    // Relief.
    Practice {
        steps: &[("Draw the elevation model as Shaded relief.", SYMBOLS), ("Add contours every 20 m.", Go::Form(Form::Contours))],
        check: |app| vec![(relief(app), "Shaded relief"), (contours(app), "Contours")],
    },
    // Topographic.
    Practice {
        steps: &[
            ("Give every layer its topographic symbol.", Go::Form(Form::Topo)),
            ("Add contours every 20 m.", Go::Form(Form::Contours)),
            ("Put the UTM grid on.", Go::Form(Form::Grid)),
        ],
        check: |app| {
            vec![
                (has_theme(app, "roads") && has_theme(app, "water"), "Roads and water on the map"),
                (contours(app), "Contours"),
                (app.session.map().graticule, "A grid"),
            ]
        },
    },
    // Globe.
    Practice {
        steps: &[
            ("Tap Show the Answer for the globe. Turn it and find Cambodia: between which latitudes and longitudes does it lie?", Go::Read),
            ("Which of the tropics is nearest to Cambodia, and on which side of the Equator does it lie?", Go::Read),
            ("Tap Show the Answer again for the flat map: which lands look larger than on the globe?", Go::Read),
        ],
        check: |app| vec![(app.session.map().projection.is_globe(), "The map as a globe")],
    },
    // Graticule.
    Practice {
        steps: &[
            ("Put latitudes and longitudes on, then the UTM grid: compare a place's two coordinates.", Go::Form(Form::Grid)),
            ("Find your school's latitude and longitude, and its UTM easting and northing.", Go::Read),
        ],
        check: |app| vec![(app.session.map().graticule, "A graticule or grid")],
    },
    // Flows.
    Practice {
        steps: &[
            ("From the villages to the health facilities, as wide as TOTPOP.", Go::Form(Form::Flows)),
            ("Which health facility do the most people go to?", Go::Read),
        ],
        check: |app| vec![(lines_with(app, &["from", "to", "value"]), "Flow lines")],
    },
    // Service areas.
    Practice {
        steps: &[
            ("Open Service Area: the roads as the network, the health facilities, breaks 1, 3, 5 km.", Go::Tool("serviceArea")),
            ("Draw the areas from dark (near) to light (far), a little transparent.", SYMBOLS),
        ],
        check: |app| vec![(named(app, GeometryType::Polygon, &["service", "area", "reach"]), "Service areas")],
    },
];

/// The numeric fields of a layer.
fn numbers(app: &RustGisApp, layer: &str) -> Vec<String> {
    app.session
        .map()
        .layer_by_name(layer)
        .map_or_else(Vec::new, |l| l.dataset.fields.iter().filter(|f| f.ty.is_numeric()).map(|f| f.name.clone()).collect())
}

fn combo(ui: &mut Ui, id: &str, label: &str, value: &mut String, options: &[String]) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(tl!(label)).size(12.0));
        egui::ComboBox::from_id_salt(id).selected_text(value.clone()).width(170.0).truncate().show_ui(ui, |ui| {
            for o in options {
                ui.selectable_value(value, o.clone(), o.as_str());
            }
        });
    });
}

/// A small form for the kinds of map Symbols doesn't draw: the student picks the layer, the
/// fields and the options; nothing is chosen for them.
fn form_ui(app: &mut RustGisApp, ui: &mut Ui, form: Form) {
    let vectors: Vec<String> = layers(app).filter(|l| !l.is_raster()).rev().map(|l| l.name.clone()).collect();
    let rasters: Vec<String> = layers(app).filter(|l| l.is_raster()).rev().map(|l| l.name.clone()).collect();
    let id = |k: &str| format!("gallery_{k}");
    egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
        let pool = if form == Form::Contours { &rasters } else { &vectors };
        if !matches!(form, Form::Grid | Form::Topo) {
            let f = &mut app.ui.phone.gis.maps.form;
            combo(ui, &id("layer"), if form == Form::Flows { "From" } else { "Layer" }, &mut f.layer, pool);
        }
        let fields = numbers(app, &app.ui.phone.gis.maps.form.layer);
        let f = &mut app.ui.phone.gis.maps.form;
        let mut action: Option<(&str, Value)> = None;
        match form {
            Form::Charts => {
                ui.horizontal(|ui| {
                    if ui.selectable_label(!f.bars, tl!("Pie")).clicked() {
                        f.bars = false;
                    }
                    if ui.selectable_label(f.bars, tl!("Bars")).clicked() {
                        f.bars = true;
                    }
                });
                ui.label(RichText::new(tl!("Fields (tap two or more):")).size(12.0));
                ui.horizontal_wrapped(|ui| {
                    for name in &fields {
                        let on = f.fields.contains(name);
                        if ui.selectable_label(on, name.as_str()).clicked() {
                            if on {
                                f.fields.retain(|x| x != name);
                            } else if f.fields.len() < 6 {
                                f.fields.push(name.clone());
                            }
                        }
                    }
                });
                let palette = ["#2563EB", "#DB2777", "#16A34A", "#F59E0B", "#7C3AED", "#0891B2"];
                let cats: Vec<Value> = f.fields.iter().zip(palette).map(|(n, c)| json!({"field": n, "color": c})).collect();
                ui.horizontal(|ui| {
                    if ui.add_enabled(cats.len() >= 2, egui::Button::new(tl!("Draw the Charts"))).clicked() {
                        let kind = if f.bars { "bar" } else { "pie" };
                        let size = if f.bars { json!(22) } else { json!({"from": 5, "to": 26}) };
                        action = Some(("layer.diagram", json!({"layer": f.layer, "kind": kind, "fields": cats, "size": size})));
                    }
                    if ui.button(tl!("Remove the Charts")).clicked() {
                        action = Some(("layer.clearDiagram", json!({"layer": f.layer})));
                    }
                });
            }
            Form::Bivariate => {
                let mut first = f.fields.first().cloned().unwrap_or_default();
                combo(ui, &id("b1"), "Variable 1", &mut first, &fields);
                f.fields = vec![first.clone()];
                combo(ui, &id("b2"), "Variable 2", &mut f.field2, &fields);
                if ui
                    .add_enabled(
                        !first.is_empty() && !f.field2.is_empty() && first != f.field2,
                        egui::Button::new(tl!("Draw Bivariate Colours")),
                    )
                    .clicked()
                {
                    action = Some(("layer.bivariate", json!({"layer": f.layer, "field1": first, "field2": f.field2, "classes": 3})));
                }
            }
            Form::Dots => {
                let mut field = f.fields.first().cloned().unwrap_or_default();
                combo(ui, &id("dots"), "Field", &mut field, &fields);
                f.fields = vec![field.clone()];
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tl!("1 dot =")).size(12.0));
                    ui.add(egui::TextEdit::singleline(&mut f.per_dot).desired_width(70.0).hint_text(tl!("auto")));
                });
                if ui.add_enabled(!field.is_empty(), egui::Button::new(tl!("Place the Dots"))).clicked() {
                    let mut p = json!({"layer": f.layer, "field": field});
                    if let Ok(v) = f.per_dot.trim().replace(',', "").parse::<f64>() {
                        p["perDot"] = json!(v);
                    }
                    action = Some(("layer.dotDensity", p));
                }
            }
            Form::Cartogram => {
                let mut field = f.fields.first().cloned().unwrap_or_default();
                combo(ui, &id("carto"), "Field", &mut field, &fields);
                f.fields = vec![field.clone()];
                ui.horizontal(|ui| {
                    if ui.selectable_label(!f.contiguous, tl!("Dorling circles")).clicked() {
                        f.contiguous = false;
                    }
                    if ui.selectable_label(f.contiguous, tl!("Contiguous")).clicked() {
                        f.contiguous = true;
                    }
                });
                if ui.add_enabled(!field.is_empty(), egui::Button::new(tl!("Make the Cartogram"))).clicked() {
                    let kind = if f.contiguous { "contiguous" } else { "dorling" };
                    action = Some(("layer.cartogram", json!({"layer": f.layer, "field": field, "kind": kind})));
                }
            }
            Form::Flows => {
                combo(ui, &id("to"), "To", &mut f.to, &vectors);
                let mut field = f.fields.first().cloned().unwrap_or_default();
                let mut options = vec![String::new()];
                options.extend(fields.iter().cloned());
                combo(ui, &id("width"), "Width by", &mut field, &options);
                f.fields = vec![field.clone()];
                if ui
                    .add_enabled(!f.layer.is_empty() && !f.to.is_empty() && f.layer != f.to, egui::Button::new(tl!("Draw the Flows")))
                    .clicked()
                {
                    let mut p = json!({"origins": f.layer, "destinations": f.to});
                    if !field.is_empty() {
                        p["value"] = json!(field);
                    }
                    action = Some(("layer.flowLines", p));
                }
            }
            Form::Contours => {
                if f.interval <= 0.0 {
                    f.interval = 10.0;
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tl!("Every")).size(12.0));
                    ui.add(egui::DragValue::new(&mut f.interval).range(0.1..=1000.0).speed(0.5));
                });
                if ui.add_enabled(!f.layer.is_empty(), egui::Button::new(tl!("Draw the Lines"))).clicked() {
                    let name = crate::i18n::fmt("Contours every {n}", &[("n", &format!("{}", f.interval))]);
                    action = Some(("raster.contours", json!({"layer": f.layer, "interval": f.interval, "name": name})));
                }
            }
            Form::Grid => {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(tl!("Latitude and Longitude")).clicked() {
                        action = Some(("map.graticule", json!({"on": true, "type": "degrees"})));
                    }
                    if ui.button(tl!("UTM Grid")).clicked() {
                        action = Some(("map.graticule", json!({"on": true, "type": "utm"})));
                    }
                    if ui.button(tl!("Off")).clicked() {
                        action = Some(("map.graticule", json!({"on": false})));
                    }
                });
            }
            Form::Topo => {
                if ui.button(tl!("Topographic Symbols")).clicked() {
                    action = Some(("map.topoStyle", json!({"lang": lang()})));
                }
            }
        }
        if let Some((cmd, p)) = action {
            match app.run(cmd, p) {
                Ok(_) => {
                    app.map.invalidate();
                    say(app, true, tl!("Done: look at the map.").to_string());
                }
                Err(e) => say(app, false, e),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_map_type_has_its_practice() {
        assert_eq!(PRACTICE.len(), RECIPES.len());
        for p in PRACTICE {
            assert!(!p.steps.is_empty());
            for (_, go) in p.steps {
                if let Go::Tool(id) = go {
                    assert!(rustgis_engine::analysis::tool(id).is_some(), "{id} is a tool");
                }
            }
        }
    }

    #[test]
    fn every_recipe_says_what_it_needs() {
        let ids = crate::khdata::theme_ids();
        for r in RECIPES {
            assert!(!r.title.is_empty() && !r.what.is_empty() && !r.lesson.is_empty());
            for t in r.themes {
                assert!(ids.contains(t), "{t} is a Cambodia Data theme");
            }
            for (level, _) in r.census {
                assert!(["province", "district", "commune", "village"].contains(level));
            }
        }
    }
}
