//! The Format pane's rows for a table or chart of the Spreadsheet's cells (`layout.setCells`).

use super::*;
use rustgis_engine::map::layout::CellsShow;

pub(super) fn cells_rows(app: &mut RustGisApp, ui: &mut Ui, li: usize, e: &Element) {
    let ElementKind::Cells(c) = &e.kind else { return };
    let id = e.id;
    let set = |app: &mut RustGisApp, mut p: Value| {
        p["layout"] = json!(li);
        p["element"] = json!(id);
        if let Err(err) = app.run("layout.setCells", p) {
            app.session.notify(err, true);
        }
    };
    ui.label(tl!("Show as"));
    egui::ComboBox::from_id_salt(("cells_show", id)).selected_text(tl!(c.show.label())).width(130.0).show_ui(ui, |ui| {
        for s in CellsShow::ALL {
            if ui.selectable_label(s == c.show, tl!(s.label())).clicked() {
                set(app, json!({"show": s.code()}));
            }
        }
    });
    ui.end_row();
    ui.label(tl!("Source"));
    ui.horizontal(|ui| {
        let name = c.source.strip_prefix("sheet:").unwrap_or(&c.source);
        let lost = app.ui.sheet_layout.lost.get(&(li, id)).cloned();
        let text = egui::RichText::new(if name.is_empty() { tl!("None").to_string() } else { name.to_string() });
        let text = if lost.is_some() { text.color(ui.visuals().warn_fg_color) } else { text };
        let tip = lost.unwrap_or_else(|| {
            crate::i18n::fmt("Follows the Spreadsheet; {n} rows at most", &[("n", &crate::sheetlayout::most_rows().to_string())])
        });
        ui.add(egui::Label::new(text).truncate()).on_hover_text(tip);
    });
    ui.end_row();
    ui.label("");
    let mut frozen = c.frozen;
    if ui.checkbox(&mut frozen, tl!("Frozen")).on_hover_text(tl!("Keep these figures when the Spreadsheet changes")).changed() {
        set(app, json!({"frozen": frozen}));
    }
    ui.end_row();
    let label = ui.label(tl!("Title"));
    let key = egui::Id::unique(("cells_title", li, id));
    let mut title = ui.data(|d| d.get_temp::<String>(key)).unwrap_or_else(|| c.title.clone());
    let r = ui.add(egui::TextEdit::singleline(&mut title).desired_width(150.0)).labelled_by(label.id);
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(key, title));
    } else {
        ui.data_mut(|d| d.remove::<String>(key));
        if r.lost_focus() && title != c.title {
            set(app, json!({"title": title}));
        }
    }
    ui.end_row();
    ui.label(tl!("Text size"));
    if let Some(v) = settled(ui, c.text_size, 3.0..=40.0, ("", " pt")) {
        set(app, json!({"textSize": v}));
    }
    ui.end_row();
    ui.label(tl!("Colour"));
    let mut accent = crate::theme::c32(c.accent);
    let resp = crate::widgets::color_button(ui, &mut accent);
    if resp.changed() {
        crate::widgets::one_step_per_press(app, &resp);
        set(app, json!({"accent": crate::theme::rgba(accent).hex()}));
    }
    ui.end_row();
    ui.label(tl!("Decimals"));
    let shown = c.decimals.map_or_else(|| tl!("As they are").to_string(), |d| d.to_string());
    egui::ComboBox::from_id_salt(("cells_decimals", id)).selected_text(shown).width(90.0).show_ui(ui, |ui| {
        if ui.selectable_label(c.decimals.is_none(), tl!("As they are")).clicked() {
            set(app, json!({"decimals": null}));
        }
        for d in 0..=4u8 {
            if ui.selectable_label(c.decimals == Some(d), d.to_string()).clicked() {
                set(app, json!({"decimals": d}));
            }
        }
    });
    ui.end_row();
    let chart = !matches!(c.show, CellsShow::Table);
    let bars = matches!(c.show, CellsShow::Columns | CellsShow::Bars);
    for (label, key, on, there) in [
        ("Header row", "header", c.header, true),
        ("Last row is the total", "total", c.total, true),
        ("Tinted rows", "stripes", c.stripes, !chart),
        ("Write the values", "values", c.values, chart),
        ("Stacked", "stacked", c.stacked, bars),
    ] {
        if !there {
            continue;
        }
        ui.label("");
        let mut v = on;
        if ui.checkbox(&mut v, tl!(label)).changed() {
            set(app, json!({key: v}));
        }
        ui.end_row();
    }
}
