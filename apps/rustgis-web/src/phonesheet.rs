//! The phone's own sheets over the app, drawn by the page (not by egui):
//!
//! - **Typing.** A phone browser shows its keyboard only for a field the finger tapped on the page,
//!   and the app's fields are drawn on a canvas, so a tap on one often brings no keyboard. On a
//!   touch screen, a field the app focuses opens a box of the page's own instead: its label, the
//!   text so far in a real field (the phone's keyboard, its languages, paste and dictation), and
//!   Done, which puts the text back in the app's field ([`TypeBox`]).
//! - **A file made.** A file the app saves or shares on a phone opens a sheet with its name and
//!   size, Send (the phone's share sheet: Telegram, mail…) and Save to the phone (its Downloads),
//!   so it is never saved where nobody looks, and sharing is from a tap of its own (a browser
//!   shares only right after one) ([`offer`]).

use std::cell::RefCell;
use std::rc::Rc;

use rustgis_ui_egui::tl;
use wasm_bindgen::JsCast as _;

/// The page's script for both sheets, installed once.
const SCRIPT: &str = r#"
if (!window.khgisSheets) {
  window.khgisSheets = true;
  const css = document.createElement('style');
  css.textContent = `
    .khgis-sheet { position: fixed; left: 0; right: 0; z-index: 10000; background: #fff; color: #1d2430;
      font: 15px system-ui, -apple-system, 'Noto Sans Khmer', sans-serif; box-shadow: 0 4px 24px rgba(0,0,0,.25);
      padding: 12px 14px; display: none; }
    .khgis-sheet.top { top: 0; border-radius: 0 0 12px 12px; }
    .khgis-sheet.bottom { bottom: 0; border-radius: 12px 12px 0 0; padding-bottom: 18px; }
    .khgis-sheet b { display: block; margin-bottom: 6px; font-size: 14px; }
    .khgis-sheet input, .khgis-sheet textarea { width: 100%; box-sizing: border-box; font-size: 16px; padding: 8px 10px;
      border: 1px solid #9fb0c2; border-radius: 8px; }
    .khgis-sheet textarea { min-height: 90px; }
    .khgis-sheet .row { display: flex; gap: 8px; justify-content: flex-end; margin-top: 10px; flex-wrap: wrap; }
    .khgis-sheet button { font: inherit; font-size: 14px; padding: 7px 14px; border-radius: 8px; border: 1px solid #9fb0c2;
      background: #f3f6f9; color: #1d2430; }
    .khgis-sheet button.main { background: #2f7fa3; border-color: #2f7fa3; color: #fff; }
    .khgis-sheet .note { font-size: 12px; color: #6b7482; margin-top: 8px; }`;
  document.head.appendChild(css);

  // Typing: the label, the text so far, Cancel and Done.
  const type = document.createElement('div');
  type.className = 'khgis-sheet top';
  type.innerHTML = '<b></b><div class="field"></div><div class="row"><button class="cancel"></button><button class="main done"></button></div>';
  document.body.appendChild(type);
  let field = null;
  const close = (text) => {
    type.style.display = 'none';
    if (field) field.blur();
    if (window.khgisTyped) window.khgisTyped(text);
  };
  type.querySelector('.cancel').onclick = () => close(null);
  type.querySelector('.done').onclick = () => close(field ? field.value : null);
  window.khgisType = (label, value, multi, cancel, done) => {
    type.querySelector('b').textContent = label;
    type.querySelector('.cancel').textContent = cancel;
    type.querySelector('.done').textContent = done;
    const box = type.querySelector('.field');
    box.innerHTML = '';
    field = document.createElement(multi ? 'textarea' : 'input');
    if (!multi) {
      field.type = 'text';
      field.enterKeyHint = 'done';
      field.onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); close(field.value); } };
    }
    field.value = value;
    box.appendChild(field);
    type.style.display = 'block';
    // Most phones open their keyboard for this; where one doesn't, a tap on the field does.
    field.focus();
    try { field.setSelectionRange(value.length, value.length); } catch (e) {}
  };

  // A file made: its name and size, Send, Save to the phone, Close.
  const offer = document.createElement('div');
  offer.className = 'khgis-sheet bottom';
  offer.innerHTML = '<b></b><div class="size note"></div><div class="row"><button class="close"></button><button class="save"></button><button class="main send"></button></div><div class="where note"></div>';
  document.body.appendChild(offer);
  offer.querySelector('.close').onclick = () => { offer.style.display = 'none'; };
  window.khgisOffer = (data, name, mime, texts) => {
    const kinds = [mime, 'text/plain'];
    let file = null;
    for (const k of kinds) {
      const f = new File([data], name, { type: k });
      if (navigator.canShare && navigator.canShare({ files: [f] })) { file = f; break; }
    }
    // A project's own extension isn't one a browser shares: sent as text, it combines and is the same.
    if (!file && name.endsWith('.kgis')) {
      const f = new File([data], name + '.txt', { type: 'text/plain' });
      if (navigator.canShare && navigator.canShare({ files: [f] })) file = f;
    }
    offer.querySelector('b').textContent = texts.ready;
    const mb = data.length / 1048576;
    offer.querySelector('.size').textContent = name + ' (' + (mb >= 1 ? mb.toFixed(1) + ' MB' : Math.max(1, Math.round(data.length / 1024)) + ' KB') + ')';
    offer.querySelector('.close').textContent = texts.close;
    const save = offer.querySelector('.save');
    const send = offer.querySelector('.send');
    const where = offer.querySelector('.where');
    save.textContent = texts.save;
    send.textContent = texts.send;
    where.textContent = texts.where;
    send.style.display = file ? '' : 'none';
    save.className = file ? 'save' : 'main save';
    send.onclick = () => {
      navigator.share({ files: [file], title: name }).then(() => { offer.style.display = 'none'; }).catch(() => {});
    };
    save.onclick = () => {
      const url = URL.createObjectURL(new Blob([data], { type: mime }));
      const a = document.createElement('a');
      a.href = url;
      a.download = name;
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 60000);
      where.textContent = texts.saved;
    };
    offer.style.display = 'block';
  };
}
"#;

/// The script in the page, once.
fn install() -> Result<(), String> {
    thread_local!(static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    if DONE.with(std::cell::Cell::get) {
        return Ok(());
    }
    js_sys::Function::new_no_args(SCRIPT).call0(&wasm_bindgen::JsValue::NULL).map_err(|e| format!("{e:?}"))?;
    DONE.with(|d| d.set(true));
    Ok(())
}

/// A file's type by its name: the share sheet and the apps it sends to go by it.
fn mime(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "pdf" => "application/pdf",
        "svg" => "image/svg+xml",
        "tif" | "tiff" => "image/tiff",
        "csv" => "text/csv",
        "txt" => "text/plain",
        "kml" => "application/vnd.google-earth.kml+xml",
        "json" | "geojson" => "application/json",
        "gpkg" => "application/geopackage+sqlite3",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

/// A file made on a phone, offered on the page's sheet: Send (the share sheet) and Save to the
/// phone.
pub(crate) fn offer(name: &str, bytes: &[u8]) -> Result<(), String> {
    install()?;
    let texts = js_sys::Object::new();
    for (k, v) in [
        ("ready", tl!("Your file is ready")),
        ("send", tl!("📤 Send (Telegram, mail…)")),
        ("save", tl!("⬇ Save to the phone")),
        ("close", tl!("Close")),
        ("where", tl!("Saved files go to the phone's Downloads (on an iPhone: Files › Downloads).")),
        ("saved", tl!("Saved: look in the phone's Downloads (on an iPhone: Files › Downloads).")),
    ] {
        js_sys::Reflect::set(&texts, &k.into(), &v.into()).map_err(|e| format!("{e:?}"))?;
    }
    let window: wasm_bindgen::JsValue = web_sys::window().ok_or("no window")?.into();
    let f = js_sys::Reflect::get(&window, &"khgisOffer".into()).map_err(|e| format!("{e:?}"))?;
    let f: js_sys::Function = f.dyn_into().map_err(|_| "the page's file sheet is missing".to_string())?;
    let args = js_sys::Array::new();
    args.push(&js_sys::Uint8Array::from(bytes));
    args.push(&name.into());
    args.push(&mime(name).into());
    args.push(&texts);
    f.apply(&wasm_bindgen::JsValue::NULL, &args).map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// Where a field being typed in the page's box is.
enum Phase {
    Idle,
    /// The box is open for the field `id`; whether what is typed replaces its text (known) or goes
    /// in at its cursor.
    Open {
        id: egui::Id,
        replace: bool,
    },
    /// Done was tapped: `text` goes into the field `id` next frame.
    Done {
        id: egui::Id,
        replace: bool,
        text: Option<String>,
    },
    /// The text went in: the field lets go of the focus.
    Settle {
        id: egui::Id,
    },
}

/// The page's typing box for the app's fields on a touch screen.
pub(crate) struct TypeBox {
    phase: Rc<RefCell<Phase>>,
}

impl TypeBox {
    /// The box, its Done and Cancel answering into the app's next frame.
    pub(crate) fn new(ctx: &egui::Context) -> Option<TypeBox> {
        install().ok()?;
        let phase = Rc::new(RefCell::new(Phase::Idle));
        let (answer, ctx) = (phase.clone(), ctx.clone());
        let typed = wasm_bindgen::closure::Closure::<dyn FnMut(wasm_bindgen::JsValue)>::new(move |v: wasm_bindgen::JsValue| {
            let mut p = answer.borrow_mut();
            if let Phase::Open { id, replace } = *p {
                *p = Phase::Done { id, replace, text: v.as_string() };
            }
            ctx.request_repaint();
        });
        let window = web_sys::window()?;
        js_sys::Reflect::set(&window, &"khgisTyped".into(), &typed.into_js_value()).ok()?;
        Some(TypeBox { phase })
    }

    /// Before the frame: a text typed in the box put in its field (all of it replaced when its
    /// text was known), or the field let go once it has.
    pub(crate) fn before(&self, ctx: &egui::Context) {
        let mut p = self.phase.borrow_mut();
        match std::mem::replace(&mut *p, Phase::Idle) {
            Phase::Done { id, replace, text } => {
                let Some(text) = text else { return };
                ctx.memory_mut(|m| m.request_focus(id));
                ctx.input_mut(|i| {
                    if replace {
                        i.events.push(egui::Event::Key {
                            key: egui::Key::A,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::COMMAND,
                        });
                        if text.is_empty() {
                            i.events.push(egui::Event::Key {
                                key: egui::Key::Backspace,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: egui::Modifiers::NONE,
                            });
                        }
                    }
                    if !text.is_empty() {
                        i.events.push(egui::Event::Text(text));
                    }
                });
                *p = Phase::Settle { id };
                ctx.request_repaint();
            }
            Phase::Settle { id } => {
                ctx.memory_mut(|m| m.surrender_focus(id));
                ctx.request_repaint();
            }
            other => *p = other,
        }
    }

    /// After the frame: a field the app has just focused opens the box with its text, and lets go
    /// of the focus meanwhile (the page's field has the keyboard).
    pub(crate) fn after(&self, ctx: &egui::Context) {
        if !matches!(*self.phase.borrow(), Phase::Idle) || !ctx.egui_wants_keyboard_input() {
            return;
        }
        let Some(id) = ctx.memory(|m| m.focused()) else { return };
        // The field's label (or its hint) and its text, from what it said of itself this frame.
        let info = ctx.output(|o| {
            o.events.iter().rev().find_map(|e| match e {
                egui::output::OutputEvent::Clicked(i) | egui::output::OutputEvent::FocusGained(i)
                    if matches!(i.role, egui::Role::TextInput | egui::Role::MultilineTextInput) =>
                {
                    Some(i.clone())
                }
                _ => None,
            })
        });
        let text = info.as_ref().and_then(|i| i.current_text_value.clone());
        let label = info.as_ref().and_then(|i| i.label.clone()).filter(|l| !l.trim().is_empty()).unwrap_or_else(|| tl!("Type").to_string());
        let replace = text.is_some();
        let value = text.unwrap_or_default();
        let Some(f) = web_sys::window()
            .and_then(|w| js_sys::Reflect::get(&w, &"khgisType".into()).ok())
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        else {
            return;
        };
        let args = js_sys::Array::new();
        for a in [label.as_str(), value.as_str()] {
            args.push(&a.into());
        }
        args.push(&value.contains('\n').into());
        args.push(&tl!("Cancel").into());
        args.push(&tl!("Done").into());
        if f.apply(&wasm_bindgen::JsValue::NULL, &args).is_ok() {
            ctx.memory_mut(|m| m.surrender_focus(id));
            *self.phase.borrow_mut() = Phase::Open { id, replace };
        }
    }
}
