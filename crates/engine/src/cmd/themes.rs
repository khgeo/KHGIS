//! Map themes and a map frame's own layers, as QGIS has them: a theme is a named set of the
//! layers shown, kept with the map, that the Layers panel switches to and a layout's map frame
//! can follow; a frame can instead lock the layers it shows (Lock layers), so the Layers panel no
//! longer changes it. A main map and its inset in one map: each frame its own layers.

use serde_json::{Value, json};

use rustgis_map::layout::ElementKind;
use rustgis_map::{MAX_THEMES, MapTheme};

use crate::{CmdResult, CommandSpec as C, Session};

pub(crate) fn commands() -> Vec<C> {
    vec![
        C::new("map.themeAdd", "Add Map Theme", "Layers › Map Themes", theme_add).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"name": text (a theme of this name is replaced), "names"?: {a layer shown: its name in the theme's legends}} → the theme: the layers shown now and how they look (symbols, labels, transparency), kept by name; a layout's frame can follow it, so one layer of many fields is a map of each"#),
        C::new("map.themeApply", "Apply Map Theme", "Layers › Map Themes", theme_apply).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"name": a theme's name} → the layers it shows, looking as they did when it was kept (the rest are hidden)"#),
        C::new("map.themeRemove", "Remove Map Theme", "Layers › Map Themes", theme_remove).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"name": a theme's name} (frames following it show the map as it is again)"#),
        C::new("layout.frameLayers", "Frame Layers", "Publish › Map Frames", frame_layers).roles(&[]).effects(crate::policy::Effects::NONE)
            .params(r#"{"layout"?, "element": a map frame's id, "lock"?: bool (true: keep the layers it shows now, as QGIS's Lock layers; false: show what the map shows), "theme"?: a theme of its map|null (follow it, as QGIS's Follow map theme; it wins over a lock; null: none)} → what it shows"#),
    ]
}

fn name_of(p: &Value) -> Result<String, String> {
    p.get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "name is a theme's name".into())
}

fn theme_add(s: &mut Session, p: &Value) -> CmdResult {
    let name = name_of(p)?;
    let shown = s.map().shown_layers();
    // How each looks goes with it, under the names given for the theme's legends.
    let mut styles: Vec<rustgis_map::LayerDress> =
        s.map().layers.iter().filter(|l| shown.contains(&l.id) && !l.is_raster()).map(rustgis_map::LayerDress::of).collect();
    if let Some(names) = p.get("names").and_then(Value::as_object) {
        for (layer, text) in names {
            let text = super::within("names", "a layer's name in a theme", text.as_str().ok_or("names is {layer: text}")?, 200)?;
            let look =
                styles.iter_mut().find(|l| l.name.eq_ignore_ascii_case(layer)).ok_or_else(|| format!("no layer '{layer}' is shown"))?;
            look.name = text;
        }
    }
    let map = s.map_mut();
    match map.themes.iter_mut().find(|t| t.name.eq_ignore_ascii_case(&name)) {
        Some(t) => (t.visible, t.styles) = (shown.clone(), styles),
        None => {
            if map.themes.len() >= MAX_THEMES {
                return Err(format!("a map keeps at most {MAX_THEMES} themes"));
            }
            map.themes.push(MapTheme { name: name.clone(), visible: shown.clone(), styles });
        }
    }
    Ok(json!({"name": name, "layers": shown}))
}

fn theme_apply(s: &mut Session, p: &Value) -> CmdResult {
    let name = name_of(p)?;
    let t = s.map().theme(&name).cloned().ok_or_else(|| format!("no theme '{name}' in this map"))?;
    for l in &mut s.map_mut().layers {
        l.visible = t.visible.contains(&l.id);
    }
    s.map_mut().wear(&t.name);
    Ok(json!({"name": t.name, "layers": t.visible}))
}

fn theme_remove(s: &mut Session, p: &Value) -> CmdResult {
    let name = name_of(p)?;
    let map = s.map_mut();
    let before = map.themes.len();
    map.themes.retain(|t| !t.name.eq_ignore_ascii_case(&name));
    if map.themes.len() == before {
        return Err(format!("no theme '{name}' in this map"));
    }
    Ok(Value::Null)
}

fn frame_layers(s: &mut Session, p: &Value) -> CmdResult {
    let li = super::layout::index(s, p)?;
    let id = super::uint(p, "element").and_then(|v| u32::try_from(v).ok()).ok_or("element is a map frame's id")?;
    let layout = s.project.layouts.get(li).ok_or("no such layout")?;
    let Some(ElementKind::MapFrame { map, .. }) = layout.element(id).map(|e| &e.kind) else {
        return Err(format!("element {id} isn't a map frame"));
    };
    let map = s.project.maps.iter().find(|m| m.name.eq_ignore_ascii_case(map)).ok_or_else(|| format!("no map '{map}'"))?;
    let mut f = layout.frame_layers.get(&id).cloned().unwrap_or_default();
    match p.get("lock") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(true)) => f.locked = Some(layout.frame_shown(id, map).unwrap_or_else(|| map.shown_layers())),
        Some(Value::Bool(false)) => f.locked = None,
        Some(_) => return Err("lock is true or false".into()),
    }
    match p.get("theme") {
        None => {}
        Some(Value::Null) => f.theme = None,
        Some(Value::String(t)) => {
            let found = map.theme(t).ok_or_else(|| format!("no theme '{t}' in the map '{}'", map.name))?;
            f.theme = Some(found.name.clone());
        }
        Some(_) => return Err("theme is a theme's name, or null".into()),
    }
    let shown = match f.theme.as_deref().and_then(|t| map.theme(t)) {
        Some(t) => Some(t.visible.clone()),
        None => f.locked.clone(),
    };
    let out = json!({"lock": f.locked.is_some(), "theme": f.theme, "layers": shown});
    let layout = s.project.layouts.get_mut(li).ok_or("no such layout")?;
    if f == rustgis_map::layout::FrameLayers::default() {
        layout.frame_layers.remove(&id);
    } else {
        layout.frame_layers.insert(id, f);
    }
    Ok(out)
}
