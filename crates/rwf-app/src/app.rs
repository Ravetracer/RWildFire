// RWildFire - a fractal flame editor written in Rust
// Copyright (C) 2026 Christian Nielebock
//
// Ported from JWildfire - an image and animation processor written in Java
// Copyright (C) 1995-2026 Andreas Maschke
//
// This program is free software: you can redistribute it and/or modify it under the terms of
// the GNU Lesser General Public License as published by the Free Software Foundation, either
// version 3 of the License, or (at your option) any later version.
//
// This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY;
// without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
// See the GNU Lesser General Public License for more details.
//
// You should have received a copy of the GNU Lesser General Public License along with this
// program. If not, see <https://www.gnu.org/licenses/>.
//
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Application shell: layout, shortcuts, file handling.

use std::path::{Path, PathBuf};
use std::time::Instant;

use egui::RichText;
use rwf_core::Flame;
use rwf_core::random::{Generator, generate, generate_with};
use rwf_core::rng::Rng;

use crate::canvas::{self, CanvasState};
use crate::doc::Document;
use crate::explorer::Explorer;
use crate::export::ExportDialog;
use crate::preview::Preview;
use crate::theme;
use crate::ui::inspector::{self, InspectorState};
use crate::ui::topbar::{self, Action, TopBarInfo};
use crate::ui::transforms::{self, TransformsState};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RenderTab {
    Interactive,
    Batch,
    Quilt,
    Movie,
    Dance,
    Mesh,
}

pub struct RwfApp {
    doc: Document,
    preview: Preview,
    canvas: CanvasState,
    transforms: TransformsState,
    inspector: InspectorState,
    explorer: Explorer,
    explorer_open: bool,
    mutagen: crate::mutagen::MutaGen,
    curves: crate::curve_editor::CurveEditor,
    /// The curve editor changed keys; re-evaluate the frame once the pointer is released.
    curves_changed: bool,
    timeline: crate::timeline::Timeline,
    export: ExportDialog,
    render: crate::render_view::InteractiveRenderer,
    batch: crate::batch_view::BatchView,
    quilt: crate::quilt_view::QuiltView,
    movie: crate::movie_view::MovieView,
    mesh: crate::mesh_view::MeshView,
    dance: crate::dance_view::DanceView,
    render_tab: RenderTab,
    browser: crate::browser::FlameBrowser,
    generator: Generator,
    rng: Rng,
    /// A random flame being generated on a background thread.
    randomizing: Option<std::sync::mpsc::Receiver<Flame>>,
    toast: Option<(String, Instant)>,
    last_title: String,
    prefs: crate::prefs::Prefs,
    prefs_window: crate::prefs::PrefsWindow,
    help: crate::help::HelpWindow,
    image_denoiser: crate::image_denoise::ImageDenoiser,
    scripts: crate::script_view::ScriptWindow,
    /// "Paste flame" was chosen: the next paste event is read as a flame.
    paste_requested: Option<Instant>,
    /// The "Save changes?" prompt is open (a close request was held back).
    close_prompt: bool,
    /// The user decided: the next close request goes through.
    allow_close: bool,
}

impl RwfApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        crate::icons::install(&cc.egui_ctx);
        let prefs = crate::prefs::Prefs::load();
        theme::apply(&cc.egui_ctx, prefs.font_percent);
        crate::ui::widgets::set_closed_sections(&prefs.closed_sections);
        let mut rng = Rng::from_entropy();
        let flame = prefs.adopt(generate(Generator::Classic, &mut rng));
        let mut app = Self {
            doc: Document::new(flame),
            preview: Preview::new(cc.wgpu_render_state.as_ref()),
            canvas: CanvasState::default(),
            transforms: TransformsState::default(),
            inspector: InspectorState::default(),
            explorer: Explorer::default(),
            explorer_open: false,
            mutagen: Default::default(),
            curves: Default::default(),
            curves_changed: false,
            timeline: Default::default(),
            export: ExportDialog::default(),
            render: Default::default(),
            batch: Default::default(),
            quilt: Default::default(),
            movie: Default::default(),
            mesh: Default::default(),
            dance: Default::default(),
            render_tab: RenderTab::Interactive,
            browser: Default::default(),
            generator: Generator::Classic,
            rng,
            randomizing: None,
            toast: None,
            last_title: String::new(),
            prefs,
            prefs_window: Default::default(),
            help: Default::default(),
            image_denoiser: Default::default(),
            scripts: Default::default(),
            paste_requested: None,
            close_prompt: false,
            allow_close: false,
        };
        app.transforms.favourites = app.prefs.favourites.clone();
        app.canvas.grid_size = app.prefs.grid_size;
        app.preview.target_quality = app.prefs.preview_quality;
        app.preview.max_seconds = app.prefs.preview_seconds;
        app.canvas.controls = app.prefs.controls;
        app.prefs.apply_profile();
        if let Some(p) = initial {
            app.open_path(&p);
        }
        app
    }

    /// A workspace (render or browser) replaces the editor panels.
    fn workspace_open(&self) -> bool {
        self.render.open || self.browser.open
    }

    fn notify(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn open_path(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e == "rwfdance") {
            match self.dance.open_file(path) {
                Ok(()) => {
                    self.render.open = true;
                    self.render_tab = RenderTab::Dance;
                }
                Err(e) => self.notify(format!("Could not open file: {e}")),
            }
            return;
        }
        match rwf_core::io::read_flames_from_file(path) {
            Ok(flames) if !flames.is_empty() => {
                let n = flames.len();
                self.doc.load(self.prefs.adopt(flames[0].clone()), Some(path.to_path_buf()));
                self.doc.library = flames;
                self.doc.library_path = Some(path.to_path_buf());
                if n > 1 {
                    self.notify(format!("{n} flames in file — browse them in Explore › File"));
                    self.explorer.mode = crate::explorer::Mode::File;
                    self.explorer_open = true;
                    self.explorer.refresh(&self.doc.flame, &self.doc.library);
                }
            }
            Ok(_) => self.notify("No flame found in file"),
            Err(e) => self.notify(format!("Could not open file: {e}")),
        }
    }

    fn save_prefs(&mut self) {
        if let Err(e) = self.prefs.save() {
            self.notify(format!("Could not save preferences: {e}"));
        }
    }

    /// Saves the editor's flame; a file with several flames keeps the others (see
    /// [`crate::doc::Document::flames_for_save`]).
    fn save_to(&mut self, path: PathBuf) {
        let existing = if path.exists() { rwf_core::io::read_flames_from_file(&path).unwrap_or_default() } else { Vec::new() };
        let (flames, index) = self.doc.flames_for_save(&path, existing);
        let result = if flames.len() == 1 {
            rwf_core::io::write_flame_to_file(&flames[0], &path).map_err(|e| e.to_string())
        } else {
            std::fs::write(&path, rwf_core::io::write_flames(&flames)).map_err(|e| e.to_string())
        };
        match result {
            Ok(()) => {
                self.doc.path = Some(path.clone());
                self.doc.dirty = false;
                let n = flames.len();
                if self.doc.library_path.as_deref() == Some(path.as_path()) {
                    self.doc.library = flames;
                    if self.explorer.mode == crate::explorer::Mode::File {
                        self.explorer.refresh(&self.doc.flame, &self.doc.library);
                    }
                }
                self.notify(if n > 1 { format!("Saved {} (flame {} of {n})", path.display(), index + 1) } else { format!("Saved {}", path.display()) });
            }
            Err(e) => self.notify(format!("Save failed: {e}")),
        }
    }

    /// Loads the flames of pasted text; `explicit`: chosen in the menu (reports when the text
    /// holds no flame).
    fn paste_flames(&mut self, text: &str, explicit: bool) {
        match rwf_core::io::read_flames(text) {
            Ok(flames) if !flames.is_empty() => {
                let n = flames.len();
                self.doc.replace(self.prefs.adopt(flames[0].clone()));
                self.doc.path = None;
                if n > 1 {
                    self.doc.library = flames;
                    self.doc.library_path = None;
                    self.explorer.mode = crate::explorer::Mode::File;
                    self.explorer_open = true;
                    self.explorer.refresh(&self.doc.flame, &self.doc.library);
                }
                self.notify(if n > 1 { format!("{n} flames pasted — browse them in Explore › File") } else { "Flame pasted".to_string() });
            }
            _ if explicit => self.notify("No flame in the clipboard"),
            _ => {}
        }
    }

    fn run(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::QuickSave => match self.prefs.quick_save(&self.doc.flame) {
                Ok(p) => self.notify(format!("Quick saved {}", p.display())),
                Err(e) => self.notify(format!("Quick save failed: {e}")),
            },
            Action::CopyFlame => {
                ctx.copy_text(rwf_core::io::write_flame(&self.doc.flame));
                self.notify("Flame copied to the clipboard");
            }
            Action::PasteFlame => {
                self.paste_requested = Some(Instant::now());
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            Action::New => {
                let mut f = Flame { bg_transparency: false, width: 1280, height: 720, ..Flame::default() };
                let mut xf = rwf_core::XForm::with_variation("linear3D", 1.0);
                xf.coefs.scale(0.5);
                f.first_layer_mut().xforms.push(xf);
                f.pixels_per_unit = 200.0;
                self.prefs.new_flame.apply(&mut f);
                let profiles = &self.prefs.render_profiles;
                if let Some(r) = profiles.default_resolution() {
                    // keep the framing: scale the zoom with the width
                    f.pixels_per_unit *= r.width as f64 / f.width as f64;
                    (f.width, f.height, f.resolution_profile) = (r.width, r.height, r.name());
                }
                if let Some(q) = profiles.qualities.iter().find(|q| q.default) {
                    (f.sample_density, f.quality_profile) = (q.quality, q.caption.clone());
                }
                self.doc.load(self.prefs.adopt(f), None);
            }
            Action::Open => {
                if let Some(p) = crate::settings::dialog(crate::settings::Folder::Flames).add_filter("Flame", &["flame", "xml"]).pick_file() {
                    self.open_path(&p);
                }
            }
            Action::Save => match self.doc.path.clone() {
                Some(p) => self.save_to(p),
                None => self.run(Action::SaveAs, ctx),
            },
            Action::SaveAs => {
                if let Some(p) = crate::settings::dialog(crate::settings::Folder::Flames).add_filter("Flame", &["flame"]).set_file_name("flame.flame").save_file() {
                    self.save_to(p);
                }
            }
            Action::Export => {
                self.export.open_for(&self.doc.flame, self.preview.gpu_available(), &self.prefs.render_profiles);
            }
            Action::Preferences => self.prefs_window.open = true,
            Action::Help => self.help.open_at(crate::help::Tab::Start),
            Action::VariationList => self.help.open_at(crate::help::Tab::Variations),
            Action::About => self.help.open_at(crate::help::Tab::About),
            Action::DenoiseImage => self.image_denoiser.open = true,
            Action::Scripts => self.scripts.open(),
            Action::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::UserManual => match crate::help::open_user_manual() {
                Ok(p) => self.notify(format!("Opening {}", p.display())),
                Err(e) => self.notify(e),
            },
            Action::Undo => self.doc.undo(),
            Action::Redo => self.doc.redo(),
            Action::Randomize => {
                // Some generators render several previews (seconds): keep the UI responsive.
                if self.randomizing.is_none() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (generator, extras, seed) = (self.generator, self.explorer.extras, self.rng.next_u64());
                    std::thread::spawn(move || {
                        let _ = tx.send(generate_with(generator, extras, &mut Rng::new(seed)));
                    });
                    self.randomizing = Some(rx);
                }
            }
            Action::ToggleTimeline => self.timeline.open = !self.timeline.open,
            Action::ToggleRender => {
                if self.render.open {
                    self.render.open = false;
                } else {
                    self.render.open_with(&self.doc.flame);
                }
            }
            Action::ToggleBrowser => {
                if self.browser.open {
                    self.browser.open = false;
                } else {
                    self.render.open = false;
                    self.browser.open_with(&self.prefs.browser_dir);
                }
            }
            Action::ToggleExplorer => {
                self.explorer_open = !self.explorer_open;
                if self.explorer_open {
                    self.explorer.generator = self.generator;
                    self.explorer.ensure_filled(&self.doc.flame, &self.doc.library);
                }
            }
        }
    }

    /// Arrow keys on the selected transform (JWildfire's keys on the flame panel): move by the
    /// move step (Ctrl ×0.1, Shift ×10); Alt+←/→ turns, Alt+↑/↓ scales by the inspector's steps.
    fn nudge_selected(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let (rot, scl, mv) = self.inspector.steps();
        let (plane, post) = (self.doc.edit_plane, self.doc.edit_post);
        let keys = ctx.input(|i| {
            let m = i.modifiers;
            let f = if m.command || m.ctrl { 0.1 } else if m.shift { 10.0 } else { 1.0 };
            [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown].map(|k| i.key_pressed(k)).map(|p| p.then_some((m.alt, f)))
        });
        if keys.iter().all(Option::is_none) {
            return;
        }
        let Some(xf) = self.doc.selected_mut() else { return };
        let a = crate::doc::edit_affine_mut(xf, plane, post);
        for (k, pressed) in keys.into_iter().enumerate() {
            let Some((alt, f)) = pressed else { continue };
            match (k, alt) {
                (0, true) => a.rotate(-rot),
                (1, true) => a.rotate(rot),
                (2, true) => a.scale(1.0 + scl / 100.0),
                (3, true) => a.scale(1.0 / (1.0 + scl / 100.0)),
                (0, false) => a.translate(-mv * f, 0.0),
                (1, false) => a.translate(mv * f, 0.0),
                (2, false) => a.translate(0.0, -mv * f),
                _ => a.translate(0.0, mv * f),
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) -> Option<Action> {
        use egui::{Key, KeyboardShortcut, Modifiers};
        // The editing shortcuts act on the editor only.
        let typing = (ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input()) || self.workspace_open();
        let mut act = None;
        ctx.input_mut(|i| {
            let c = Modifiers::COMMAND;
            let cs = Modifiers::COMMAND | Modifiers::SHIFT;
            if i.consume_shortcut(&KeyboardShortcut::new(cs, Key::Z)) || i.consume_shortcut(&KeyboardShortcut::new(c, Key::Y)) {
                act = Some(Action::Redo);
            } else if i.consume_shortcut(&KeyboardShortcut::new(c, Key::Z)) {
                act = Some(Action::Undo);
            } else if i.consume_shortcut(&KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::ALT, Key::S)) {
                act = Some(Action::QuickSave);
            } else if i.consume_shortcut(&KeyboardShortcut::new(cs, Key::S)) {
                act = Some(Action::SaveAs);
            } else if i.consume_shortcut(&KeyboardShortcut::new(c, Key::S)) {
                act = Some(Action::Save);
            } else if i.consume_shortcut(&KeyboardShortcut::new(c, Key::O)) {
                act = Some(Action::Open);
            } else if i.consume_shortcut(&KeyboardShortcut::new(c, Key::N)) {
                act = Some(Action::New);
            } else if i.consume_shortcut(&KeyboardShortcut::new(c, Key::E)) {
                act = Some(Action::Export);
            } else if i.consume_shortcut(&KeyboardShortcut::new(c, Key::Q)) {
                act = Some(Action::Quit);
            } else if i.consume_key(Modifiers::NONE, Key::F1) {
                act = Some(Action::Help);
            } else if !typing && i.consume_key(Modifiers::NONE, Key::Space) {
                if self.timeline.open {
                    self.timeline.playing = !self.timeline.playing;
                } else {
                    act = Some(Action::Randomize);
                }
            }
        });
        if !typing {
            let (fit, del) = ctx.input(|i| (i.key_pressed(egui::Key::F) && i.modifiers.is_none(), i.key_pressed(egui::Key::Delete)));
            if fit {
                let mut f = self.doc.flame.clone();
                if rwf_core::render::analysis::auto_frame(&mut f) {
                    self.doc.flame = f;
                }
            }
            self.nudge_selected(ctx);
            if del {
                if let Some((kind, i)) = self.doc.selection.kind() {
                    let list = self.doc.layer_mut().xforms_of_mut(kind);
                    if i < list.len() {
                        list.remove(i);
                    }
                }
                self.doc.fix_selection();
            }
        }
        act
    }
}

impl RwfApp {
    /// A render job that closing the window would cancel.
    fn running_job(&self) -> Option<&'static str> {
        if self.batch.is_running() {
            Some("The batch renderer is still rendering.")
        } else if self.quilt.is_running() {
            Some("A quilt is still being rendered (finished tiles are kept).")
        } else if self.movie.is_running() {
            Some("A movie is still being rendered.")
        } else if self.dance.is_running() {
            Some("A dance video is still being rendered.")
        } else if self.mesh.is_running() {
            Some("The mesh generator is still sampling.")
        } else {
            None
        }
    }

    /// Holds back closing the window (close button, File › Quit) while the flame has unsaved
    /// changes or a render job runs, and asks what to do.
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && (self.doc.dirty || self.running_job().is_some()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_prompt = true;
        }
        if !self.close_prompt {
            return;
        }
        let job = self.running_job();
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("close-prompt")).show(ctx, |ui| {
            ui.set_width(380.0);
            if self.doc.dirty {
                ui.label(RichText::new("Save changes?").strong().size(theme::fs(16.0)));
                ui.add_space(4.0);
                let name = self.doc.title();
                ui.label(format!("The flame \"{}\" has changes that are not saved.", name.trim_end_matches(" •")));
            } else {
                ui.label(RichText::new("Quit RWildFire?").strong().size(theme::fs(16.0)));
            }
            if let Some(job) = job {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("{job} Quitting stops it.")).color(theme::WARN));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if self.doc.dirty {
                    if ui.add(egui::Button::new(RichText::new("Save").strong()).fill(theme::ACCENT_DIM)).clicked() {
                        choice = Some("save");
                    }
                    if ui.button("Don't save").clicked() {
                        choice = Some("discard");
                    }
                } else if ui.add(egui::Button::new(RichText::new("Quit").strong()).fill(theme::ACCENT_DIM)).clicked() {
                    choice = Some("discard");
                }
                if ui.button("Cancel").clicked() {
                    choice = Some("cancel");
                }
            });
        });
        if modal.should_close() && choice.is_none() {
            choice = Some("cancel");
        }
        match choice {
            Some("save") => {
                let path = self.doc.path.clone().or_else(|| {
                    crate::settings::dialog(crate::settings::Folder::Flames).add_filter("Flame", &["flame"]).set_file_name("flame.flame").save_file()
                });
                match path {
                    Some(p) => {
                        self.save_to(p);
                        // Only quit when the flame really was saved.
                        if !self.doc.dirty {
                            self.close_now(ctx);
                        }
                    }
                    None => self.close_prompt = false,
                }
            }
            Some("discard") => self.close_now(ctx),
            Some(_) => self.close_prompt = false,
            None => {}
        }
    }

    fn close_now(&mut self, ctx: &egui::Context) {
        self.close_prompt = false;
        self.allow_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

impl eframe::App for RwfApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_close_request(&ctx);
        // Sections opened or closed since the last frame: keep them in the preferences.
        let closed = crate::ui::widgets::closed_sections();
        if closed != self.prefs.closed_sections {
            self.prefs.closed_sections = closed;
            self.save_prefs();
        }

        // Dropped files
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if self.render.open {
            self.browser.open = false;
        }
        if self.browser.open && dropped.first().is_some_and(|p| p.is_dir()) {
            self.prefs.browser_dir = dropped[0].to_string_lossy().to_string();
            self.browser.set_root(dropped[0].clone());
            self.save_prefs();
        } else if self.render.open && self.render_tab == RenderTab::Batch && !dropped.is_empty() {
            let flames: Vec<PathBuf> = dropped.iter().filter(|p| crate::batch_view::is_flame_file(p)).cloned().collect();
            self.batch.add_paths(&flames);
        } else if let Some(p) = dropped.first() {
            self.browser.open = false;
            self.open_path(p);
        }
        self.batch.poll(&ctx);
        self.quilt.poll(&ctx);
        self.explorer.batch_size = self.prefs.batch_size;
        self.explorer.refresh_mode = self.prefs.batch_refresh;
        if self.explorer.new_flame != self.prefs.new_flame {
            self.explorer.new_flame = self.prefs.new_flame.clone();
        }

        if let Some(rx) = &self.randomizing {
            match rx.try_recv() {
                Ok(mut f) => {
                    self.randomizing = None;
                    self.prefs.new_flame.apply_to_random(&mut f);
                    self.doc.replace(self.prefs.adopt(f));
                    self.doc.path = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(50)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.randomizing = None,
            }
        }

        let mut action = self.shortcuts(&ctx);
        // Clipboard: Ctrl+C / Ctrl+V outside text fields copy and paste flames.
        let typing = ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input();
        let (copy, pasted) = ctx.input(|i| {
            let copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let pasted = i.events.iter().find_map(|e| if let egui::Event::Paste(t) = e { Some(t.clone()) } else { None });
            (copy, pasted)
        });
        // a menu paste request expires (empty clipboards send no paste event)
        self.paste_requested = self.paste_requested.filter(|t| t.elapsed().as_secs_f32() < 1.0);
        if let Some(text) = pasted
            && (self.paste_requested.is_some() || (!typing && !self.workspace_open()))
        {
            let explicit = self.paste_requested.take().is_some();
            self.paste_flames(&text, explicit);
        }
        if copy && !typing && !self.workspace_open() {
            action = Some(Action::CopyFlame);
        }
        self.timeline.update(&ctx, &mut self.doc);

        // ---- top bar ----
        egui::Panel::top("topbar").exact_size(46.0).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 6))).show(ui, |ui| {
            let title = self.doc.title();
            let info = TopBarInfo {
                title: &title,
                can_undo: self.doc.can_undo(),
                can_redo: self.doc.can_redo(),
                explorer_open: self.explorer_open,
                timeline_open: self.timeline.open,
                render_open: self.render.open,
                browser_open: self.browser.open,
                render_busy: self.batch.is_running() || self.quilt.is_running() || self.movie.is_running() || self.mesh.is_running() || self.dance.is_running(),
                randomizing: self.randomizing.is_some(),
            };
            let names: Vec<String> = self.prefs.profiles.iter().map(|p| p.name.clone()).collect();
            let before = self.prefs.active_profile.clone();
            if let Some(a) = topbar::show(ui, &info, &mut self.generator, &mut self.explorer.extras, &names, &mut self.prefs.active_profile) {
                action = Some(a);
            }
            if self.prefs.active_profile != before {
                self.prefs.apply_profile();
                if let Err(e) = self.prefs.save() {
                    self.toast = Some((format!("Could not save preferences: {e}"), Instant::now()));
                }
            }
        });

        // ---- interactive renderer (replaces the editor panels) ----
        if self.render.open {
            egui::Panel::top("render-tabs").exact_size(36.0).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 4))).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.selectable_value(&mut self.render_tab, RenderTab::Interactive, "Interactive").on_hover_text("One flame, progressive, with pause and resume");
                    let batch = if self.batch.is_running() { "Batch •" } else { "Batch" };
                    ui.selectable_value(&mut self.render_tab, RenderTab::Batch, batch).on_hover_text("Render a queue of flames to files");
                    let quilt = if self.quilt.is_running() { "Quilt •" } else { "Quilt" };
                    ui.selectable_value(&mut self.render_tab, RenderTab::Quilt, quilt).on_hover_text("Very large images, rendered tile by tile");
                    let movie = if self.movie.is_running() { "Movie •" } else { "Movie" };
                    ui.selectable_value(&mut self.render_tab, RenderTab::Movie, movie).on_hover_text("A movie from flames that fade or morph into each other");
                    let dance = if self.dance.is_running() { "Dance •" } else { "Dance" };
                    ui.selectable_value(&mut self.render_tab, RenderTab::Dance, dance).on_hover_text("Dancing flames: a pool of flames moved by music in real time");
                    let mesh = if self.mesh.is_running() { "Mesh •" } else { "Mesh" };
                    ui.selectable_value(&mut self.render_tab, RenderTab::Mesh, mesh).on_hover_text("A 3D mesh (OBJ, PLY) of the flame");
                });
            });
            match self.render_tab {
                RenderTab::Interactive => {
                    if let Some(f) = self.render.show(ui, frame, &self.doc.flame, self.preview.gpu_context()) {
                        self.doc.replace(self.prefs.adopt(f));
                        self.render.open = false;
                        self.notify("Flame loaded into the editor");
                    }
                }
                RenderTab::Batch => self.batch.show(ui, &self.doc, self.preview.gpu_available(), &self.prefs.render_profiles),
                RenderTab::Quilt => {
                    self.quilt.sync_flame(&self.doc);
                    self.quilt.show(ui, &self.doc, self.preview.gpu_available());
                }
                RenderTab::Mesh => self.mesh.show(ui, &self.doc),
                RenderTab::Dance => {
                    if let Some(f) = self.dance.show(ui, frame, &self.doc.flame, self.preview.gpu_context(), (self.generator, self.explorer.extras)) {
                        self.doc.replace(self.prefs.adopt(f));
                        self.render.open = false;
                        self.notify("Flame loaded into the editor");
                    }
                }
                RenderTab::Movie => {
                    if let Some(f) = self.movie.show(ui, &self.doc, self.preview.gpu_context(), (self.generator, self.explorer.extras)) {
                        self.doc.replace(self.prefs.adopt(f));
                        self.render.open = false;
                        self.notify("Flame loaded into the editor");
                    }
                }
            }
        }

        // ---- flame browser (replaces the editor panels) ----
        if self.browser.open {
            match self.browser.show(ui) {
                Some(crate::browser::BrowserAction::Open(p)) => {
                    self.browser.open = false;
                    self.open_path(&p);
                }
                Some(crate::browser::BrowserAction::ToBatch(p)) => {
                    self.batch.add_paths(&[p]);
                    self.browser.open = false;
                    self.render.open = true;
                    self.render_tab = RenderTab::Batch;
                }
                Some(crate::browser::BrowserAction::ToMesh(p)) => match rwf_core::io::read_flames_from_file(&p) {
                    _ if self.mesh.is_running() => self.notify("The mesh generator is busy"),
                    Ok(flames) if !flames.is_empty() => {
                        self.mesh.load_flame(&flames[0]);
                        self.browser.open = false;
                        self.render.open = true;
                        self.render_tab = RenderTab::Mesh;
                    }
                    Ok(_) => self.notify("No flame found in file"),
                    Err(e) => self.notify(format!("Could not open file: {e}")),
                },
                Some(crate::browser::BrowserAction::FolderChosen(p)) => {
                    self.prefs.browser_dir = p.to_string_lossy().to_string();
                    self.save_prefs();
                }
                None => {}
            }
        }

        // ---- explorer strip ----
        if self.explorer_open && !self.workspace_open() {
            egui::Panel::bottom("explorer").resizable(false).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 8))).show(ui, |ui| {
                if let Some((f, file_index)) = self.explorer.show(ui, &self.doc.flame, &self.doc.library) {
                    self.doc.replace(self.prefs.adopt(f));
                    // A flame of the opened file: Save writes it back into its place.
                    if let (Some(i), Some(p)) = (file_index, self.doc.library_path.clone()) {
                        self.doc.source = Some((p, i));
                    }
                }
                if std::mem::take(&mut self.explorer.open_mutagen) {
                    self.mutagen.open_with(&self.doc.flame);
                }
            });
        }

        // ---- timeline ----
        if self.timeline.open && !self.workspace_open() {
            egui::Panel::bottom("timeline").resizable(false).exact_size(crate::timeline::Timeline::panel_height(&self.doc.flame)).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 8))).show(ui, |ui| {
                self.timeline.show(ui, &mut self.doc);
            });
        }
        if let Some(path) = self.timeline.curve_request.take() {
            self.curves.open_with(path);
        }

        if !self.workspace_open() {
            // ---- left: transforms ----
            egui::Panel::left("transforms").resizable(true).default_size(310.0).size_range(240.0..=460.0).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(10, 8))).show(ui, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    transforms::show(ui, &mut self.doc, &mut self.transforms);
                });
            });

            // ---- right: inspector ----
            egui::Panel::right("inspector").resizable(true).default_size(340.0).size_range(300.0..=520.0).frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(12, 10))).show(ui, |ui| {
                inspector::show(ui, &mut self.doc, &mut self.inspector, &mut self.preview, &mut self.canvas);
            });

            // ---- center: canvas ----
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::CANVAS)).show(ui, |ui| {
                canvas::show(ui, frame, &mut self.doc, &mut self.canvas, &mut self.preview);
            });
        }

        self.help.show(&ctx);
        self.image_denoiser.show(&ctx);
        if let Some(out) = self.scripts.show(&ctx, &self.doc.flame) {
            if let Some(f) = out.flame {
                self.doc.replace(f);
            }
            if !out.flames.is_empty() {
                let n = out.flames.len();
                self.doc.library = out.flames;
                self.doc.library_path = None;
                self.explorer.mode = crate::explorer::Mode::File;
                self.explorer_open = true;
                self.explorer.refresh(&self.doc.flame, &self.doc.library);
                self.notify(format!("The script created {n} flame(s) — browse them in Explore › File"));
            }
        }
        if std::mem::take(&mut self.scripts.show_reference) {
            self.help.open_at(crate::help::Tab::Scripting);
        }
        self.export.show(&ctx, &self.doc.flame, self.preview.gpu_context(), &self.prefs.render_profiles);
        if let Some((res, qual)) = self.export.chosen_profiles.take()
            && (self.doc.flame.resolution_profile != res || self.doc.flame.quality_profile != qual)
        {
            self.doc.flame.resolution_profile = res;
            self.doc.flame.quality_profile = qual;
        }
        let mut playhead = self.timeline.current_frame();
        self.curves_changed |= self.curves.show(&ctx, &mut self.doc.flame, &mut playhead);
        if playhead != self.timeline.current_frame() {
            self.timeline.frame = playhead;
            self.timeline.playing = false;
        }
        if let Some(f) = self.mutagen.show(&ctx, &self.doc.flame) {
            self.doc.replace(self.prefs.adopt(f));
            self.notify("Flame loaded into the editor");
        }
        let current = self.doc.layer().gradient.clone();
        if let Some(g) = self.inspector.library.show_window(&ctx, &current) {
            self.doc.layer_mut().gradient = g;
        }

        self.canvas.double_click = self.prefs.double_click;
        if std::mem::take(&mut self.canvas.open_render) && !self.render.open {
            self.render.open_with(&self.doc.flame);
        }
        let preview_quality = self.prefs.preview_quality;
        let font_percent = self.prefs.font_percent;
        if self.prefs_window.show(&ctx, &mut self.prefs) {
            if self.prefs.font_percent != font_percent {
                theme::apply(&ctx, self.prefs.font_percent);
            }
            self.canvas.grid_size = self.prefs.grid_size;
            if self.prefs.preview_quality != preview_quality {
                self.preview.target_quality = self.prefs.preview_quality;
            }
            self.preview.max_seconds = self.prefs.preview_seconds;
            self.canvas.controls = self.prefs.controls;
            self.prefs.apply(&mut self.doc.flame);
            self.prefs.apply_profile();
            self.transforms.favourites = self.prefs.favourites.clone();
        }
        if std::mem::take(&mut self.transforms.favourites_changed) {
            self.prefs.favourites = self.transforms.favourites.clone();
            self.prefs.apply_profile();
            if let Err(e) = self.prefs.save() {
                self.notify(format!("Could not save preferences: {e}"));
            }
        }

        if let Some(a) = action {
            self.run(a, &ctx);
        }

        // Toast
        if let Some((msg, t)) = &self.toast {
            if t.elapsed().as_secs_f32() < 4.0 {
                egui::Area::new(egui::Id::new("toast")).anchor(egui::Align2::CENTER_TOP, [0.0, 58.0]).interactable(false).show(&ctx, |ui| {
                    egui::Frame::new().fill(theme::SURFACE).corner_radius(8).inner_margin(egui::Margin::symmetric(14, 8)).show(ui, |ui| {
                        ui.label(RichText::new(msg).color(theme::TEXT));
                    });
                });
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            } else {
                self.toast = None;
            }
        }

        // History + window title
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        if self.curves_changed && !pointer_down {
            self.curves_changed = false;
            self.timeline.invalidate();
        }
        self.timeline.auto_key(&mut self.doc, pointer_down);
        self.doc.commit_if_settled(pointer_down);
        let title = format!("{} — RWildFire", self.doc.title());
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}
