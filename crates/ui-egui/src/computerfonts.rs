//! The computer's fonts in the browser: a page can't read the font folders, so the web app lists
//! them through the Local Font Access API (`queryLocalFonts`, Chrome and Edge) when the user asks,
//! which the browser allows once. The font pickers offer it while the list is empty; the web app
//! sets the hook ([`set_hook`]) and says how it went ([`report`]), which the next frame tells the
//! user, drawing the map and the page again in the fonts they name. The desktop app reads the
//! font folders itself and has no hook.

use std::sync::{Mutex, OnceLock};

use egui::Ui;
use rustgis_engine::render::families;

use crate::tl;

/// What asks the browser for the computer's fonts (the web app's).
static HOOK: OnceLock<fn()> = OnceLock::new();

/// Where asking stands: asked and not answered yet, and an answer not yet told.
#[derive(Default)]
struct State {
    asking: bool,
    answer: Option<Result<usize, String>>,
}

static STATE: Mutex<State> = Mutex::new(State { asking: false, answer: None });

/// Sets what asks the browser for the computer's fonts; it calls [`report`] when it knows.
pub fn set_hook(ask: fn()) {
    let _ = HOOK.set(ask);
}

/// How asking went: the number of families listed, or why there are none.
pub fn report(answer: Result<usize, String>) {
    if let Ok(mut s) = STATE.lock() {
        s.asking = false;
        s.answer = Some(answer);
    }
}

/// Whether the computer's fonts can be asked for and aren't listed yet.
pub(crate) fn offered() -> bool {
    HOOK.get().is_some() && families::installed().is_empty()
}

/// Asks for them (once at a time).
pub(crate) fn ask() {
    let Some(hook) = HOOK.get() else { return };
    if let Ok(mut s) = STATE.lock() {
        if s.asking {
            return;
        }
        s.asking = true;
    }
    hook();
}

/// The answer to tell, once: what to say, and whether it is a problem.
pub(crate) fn take_report() -> Option<(String, bool)> {
    let answer = STATE.lock().ok()?.answer.take()?;
    Some(match answer {
        Ok(n) => (crate::i18n::fmt("This computer's fonts are ready: {count} families", &[("count", &n.to_string())]), false),
        Err(e) => (crate::i18n::fmt("This computer's fonts couldn't be used: {error}", &[("error", &e)]), true),
    })
}

/// A button asking for the computer's fonts, where they can be and aren't listed yet (the
/// browser); the browser asks the user first.
pub(crate) fn button(ui: &mut Ui) {
    if !offered() {
        return;
    }
    let asking = STATE.lock().is_ok_and(|s| s.asking);
    let label = if asking { tl!("Waiting for the browser…") } else { tl!("Use This Computer's Fonts…") };
    let r = ui
        .add_enabled(!asking, egui::Button::new(label))
        .on_hover_text(tl!("Lists the fonts installed on this computer so labels and layouts can use them, as the desktop app does. The browser asks you to allow it once (Chrome or Edge)."));
    if r.clicked() {
        ask();
    }
    if asking {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_told_once() {
        report(Ok(42));
        let (said, problem) = take_report().unwrap();
        assert!(said.contains("42") && !problem);
        assert!(take_report().is_none());
        report(Err("not allowed".into()));
        assert!(take_report().is_some_and(|(s, p)| s.contains("not allowed") && p));
    }
}
