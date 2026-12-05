//! Asks before the interface removes layers: Remove or Cancel, with "Don't ask again". The
//! answer is kept (`confirm_remove_layer` in the preferences) and **Settings › Ask Before
//! Removing Layers** (`ui.confirmRemoveLayer`) turns the question back on.
//!
//! Only what the user does in the interface asks: the Layer menu and Command Search (through
//! [`RustGisApp::run_by_user`]), the Layers pane's Remove button, its right-click Remove and the
//! Delete key there. Scripts, tools that replace their own layers, the AI Assistant and agents
//! remove layers without asking, and Undo brings removed layers back either way.

use egui::vec2;
use serde_json::{Value, json};

use crate::RustGisApp;
use crate::theme::{Tokens, semibold};

/// The preference that keeps the answer to "Don't ask again".
pub(crate) const PREF: &str = "confirm_remove_layer";

/// What waits for the answer: the layers to remove, by id, fixed when asked (a click elsewhere
/// mustn't change which go).
#[derive(Default)]
pub(crate) struct RemovePromptState {
    pub asking: Option<Vec<u32>>,
    pub dont_ask: bool,
}

/// The layers `params` names (`layer`: a name, an id or a list), else the layer selection.
fn targets(app: &RustGisApp, params: &Value) -> Vec<u32> {
    let m = app.session.map();
    let one = |v: &Value| match v {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|id| m.layer(*id).is_some()),
        Value::String(s) => m.layer_by_name(s).map(|l| l.id),
        _ => None,
    };
    match params.get("layer") {
        Some(Value::Array(a)) => a.iter().filter_map(one).collect(),
        Some(v @ (Value::Number(_) | Value::String(_))) => one(v).into_iter().collect(),
        _ => app.session.selected_layers(),
    }
}

/// Removes the layers `params` names as the user asked: at once when the question is off,
/// else once the dialog's Remove is pressed.
pub(crate) fn remove_layers(app: &mut RustGisApp, params: Value) -> Result<Value, String> {
    if !app.ui.confirm_remove_layer {
        return app.run("layer.remove", params);
    }
    let ids = targets(app, &params);
    if ids.is_empty() {
        // Nothing to name: the command says why.
        return app.run("layer.remove", params);
    }
    app.remove_prompt.asking = Some(ids);
    app.remove_prompt.dont_ask = false;
    Ok(Value::Null)
}

/// The dialog, while it asks.
pub(crate) fn show(app: &mut RustGisApp, ctx: &egui::Context) {
    let Some(ids) = app.remove_prompt.asking.clone() else { return };
    let names: Vec<String> = ids.iter().filter_map(|id| app.session.map().layer(*id).map(|l| l.name.clone())).collect();
    if names.is_empty() {
        // Gone meanwhile (Undo, a script): nothing left to ask about.
        app.remove_prompt.asking = None;
        return;
    }
    let t = Tokens::get(ctx);
    let mut answer = None;
    let frame = egui::Frame::popup(&ctx.global_style());
    let width = crate::widgets::dialog_width(ctx, 380.0, frame);
    egui::Modal::new(egui::Id::unique("remove_layer_prompt")).frame(frame).show(ctx, |ui| {
        ui.set_width(width);
        let title = if names.len() == 1 {
            crate::i18n::fmt("Remove the layer {name}?", &[("name", &names[0])])
        } else {
            crate::i18n::fmt("Remove {n} layers?", &[("n", &names.len().to_string())])
        };
        ui.label(egui::RichText::new(title).font(semibold(15.0)));
        if names.len() > 1 {
            let mut list = names.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
            if names.len() > 8 {
                list.push_str(", …");
            }
            ui.label(egui::RichText::new(list).color(t.text_dim));
        }
        ui.add_space(4.0);
        ui.label(tl!("It leaves the project, not its file on disk. Undo brings it back."));
        ui.add_space(6.0);
        ui.checkbox(&mut app.remove_prompt.dont_ask, tl!("Don't ask again"))
            .on_hover_text(tl!("Turn the question back on in Settings › Ask Before Removing Layers"));
        ui.add_space(10.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min).with_main_wrap(true), |ui| {
            if crate::widgets::dialog_button(ui, tl!("Remove"), Some(t.accent), vec2(84.0, 28.0)).clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                answer = Some(true);
            }
            if crate::widgets::dialog_button(ui, tl!("Cancel"), None, vec2(84.0, 28.0)).clicked()
                || ui.input(|i| i.key_pressed(egui::Key::Escape))
            {
                answer = Some(false);
            }
        });
    });
    let Some(remove) = answer else { return };
    app.remove_prompt.asking = None;
    ctx.request_repaint();
    if remove {
        if app.remove_prompt.dont_ask {
            set_confirm(app, false);
        }
        if let Err(e) = app.run("layer.remove", json!({"layer": ids})) {
            app.session.notify(e, true);
        }
        app.map.invalidate();
    }
}

/// Turns the question on or off, and keeps it so.
pub(crate) fn set_confirm(app: &mut RustGisApp, on: bool) {
    app.ui.confirm_remove_layer = on;
    if let Some(save) = &app.services.save_pref {
        save(PREF, if on { "true" } else { "false" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_asks_until_told_not_to() {
        let mut app = RustGisApp::with_sample();
        let before = app.session.map().layers.len();
        let id = app.session.map().layers[0].id;
        remove_layers(&mut app, json!({"layer": id})).unwrap();
        // Asked, nothing removed yet.
        assert_eq!(app.remove_prompt.asking, Some(vec![id]));
        assert_eq!(app.session.map().layers.len(), before);
        // Off: removed at once, as scripts do.
        app.remove_prompt.asking = None;
        set_confirm(&mut app, false);
        remove_layers(&mut app, json!({"layer": id})).unwrap();
        assert!(app.remove_prompt.asking.is_none());
        assert_eq!(app.session.map().layers.len(), before - 1);
    }
}
