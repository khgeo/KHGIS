//! The phone GIS lab's Map Gallery: the map types of the Cartography book (khgeo.github.io/
//! cartography), each made in one tap for the study area: its data loaded (the 2008 census, built
//! in; OpenStreetMap's roads, water, villages, schools and health facilities; the Copernicus
//! elevation model), then drawn as the lesson draws it. The map is then the student's to change in
//! Symbols, Labels and Layout.

use egui::{RichText, Ui};
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::phonelabs::{big, chips, heading, note};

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
}

/// The gallery's choice and the map under way.
#[derive(Default)]
pub struct Gallery {
    pub pick: usize,
    pending: Option<Pending>,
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
            let _ = run(app, "raster.reliefLook", json!({"layer": dem, "look": "earth-contours"}));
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

/// The Map Gallery step.
pub fn step(app: &mut RustGisApp, ui: &mut Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    note(
        ui,
        tl!(
            "The map types of the Cartography book, each made in one tap for the study area. Then change it in Symbols, Labels and Layout."
        ),
    );
    let items: Vec<(usize, &str)> = RECIPES.iter().enumerate().map(|(i, r)| (i, tl!(r.title))).collect();
    let current = app.ui.phone.gis.maps.pick.min(RECIPES.len() - 1);
    if let Some(i) = chips(ui, &items, current, false) {
        app.ui.phone.gis.maps.pick = i;
    }
    let Some(r) = RECIPES.get(app.ui.phone.gis.maps.pick) else { return };
    heading(ui, tl!(r.title));
    ui.label(RichText::new(tl!(r.lesson)).size(11.5).color(t.text_dim));
    note(ui, tl!(r.what));
    let mut needs: Vec<String> = Vec::new();
    if !r.census.is_empty() {
        needs.push(tl!("the 2008 census (built in)").to_string());
    }
    if !r.themes.is_empty() {
        needs.push(tl!("OpenStreetMap data (downloaded)").to_string());
    }
    if r.dem {
        needs.push(tl!("the elevation model (downloaded)").to_string());
    }
    if !needs.is_empty() {
        ui.label(RichText::new(crate::i18n::fmt("Uses {what}.", &[("what", &needs.join(", "))])).size(11.5).color(t.text_dim));
    }
    let busy = app.ui.phone.gis.maps.pending.is_some();
    if big(ui, tl!("Make This Map"), true, !busy) {
        start(app, app.ui.phone.gis.maps.pick);
    }
    if busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(tl!("Loading the data and drawing the map…")).size(12.0));
        });
    }
}

fn say(app: &mut RustGisApp, ok: bool, text: String) {
    app.ui.phone.gis.log.push((ok, text));
}

fn start(app: &mut RustGisApp, recipe: usize) {
    let Some(r) = RECIPES.get(recipe) else { return };
    if r.census.iter().any(|c| c.0 == "village") && app.ui.rslab.province.is_empty() {
        return say(app, false, tl!("Village maps need a province, district or commune as the study area (in 1 Data).").to_string());
    }
    if (!r.themes.is_empty() || r.dem) && crate::rslab::area(app).is_err() {
        return say(app, false, tl!("Choose the study area first, in 1 Data.").to_string());
    }
    app.ui.phone.gis.maps.pending = Some(Pending { recipe, ..Pending::default() });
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
        match app.run("khgis.census", q) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
