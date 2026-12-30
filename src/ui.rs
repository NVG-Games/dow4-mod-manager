//! The window. Drawing only collects `Action`s; they are applied after the frame is laid out,
//! so the code that changes the game folder never runs in the middle of drawing.

use crate::i18n::Lang;
use crate::installer::{self, InstallOptions};
use crate::loader::{self, Health, LoaderState};
use crate::mods::{self, ModStatus};
use crate::net::{self, Catalog, NexusMod, NexusUser};
use crate::paths::{self, GameInstall};
use crate::state::{ModKind, ModSource, State};
use eframe::egui::{self, Align, Color32, CornerRadius, Layout, Margin, RichText, Stroke, Vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

const BG: Color32 = Color32::from_rgb(0x14, 0x16, 0x1b);
const PANEL: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x24);
const CARD: Color32 = Color32::from_rgb(0x21, 0x25, 0x2e);
const LINE: Color32 = Color32::from_rgb(0x30, 0x35, 0x42);
const TEXT: Color32 = Color32::from_rgb(0xe2, 0xe6, 0xed);
const MUTED: Color32 = Color32::from_rgb(0x8d, 0x95, 0xa6);
const AMBER: Color32 = Color32::from_rgb(0xe6, 0xa5, 0x3a);
const GREEN: Color32 = Color32::from_rgb(0x45, 0xb9, 0x84);
const RED: Color32 = Color32::from_rgb(0xe0, 0x5a, 0x55);
const BLUE: Color32 = Color32::from_rgb(0x5f, 0xa3, 0xe0);
const HINT: Color32 = Color32::from_rgb(0x5a, 0x61, 0x70);

#[derive(Default, Debug, Clone)]
pub struct StartOptions {
    pub game: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub tab: Option<String>,
    pub lang: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Mods,
    Browse,
    Profiles,
    Loader,
    Log,
    Settings,
}

enum Action {
    Refresh,
    SetLang(Lang),
    SetGamePath(String),
    Toggle(String, bool),
    Uninstall(String),
    InstallZip(PathBuf),
    SetActive(bool),
    Launch,
    Open(String),
    SaveProfile(String),
    ApplyProfile(String),
    DeleteProfile(String),
    FixCfg,
    PurgeAll,
    FetchCatalog,
    InstallCatalog(usize),
    InstallLoaderFromCatalog,
    SaveNexusKey,
    ForgetNexusKey,
    NexusList(&'static str),
    NexusInstall(u32, String),
    CheckUpdates,
    UpdateMod(String),
    DismissGameUpdate,
    GoTo(Tab),
}

/// Results coming back from worker threads.
enum Msg {
    Progress(String),
    Catalog(Result<Catalog, String>),
    Downloaded(Result<(PathBuf, InstallOptions), String>),
    /// Nexus refused a direct download (no Premium): the mod's files page is opened instead.
    NeedBrowser(u32, String),
    NexusUser(Result<NexusUser, String>),
    NexusList(Result<Vec<NexusMod>, String>),
    Updates(HashMap<String, String>, Vec<String>),
}

struct ModRow {
    id: String,
    name: String,
    detail: String,
    enabled: bool,
    status: ModStatus,
    nexus_id: Option<u32>,
    folder: Option<PathBuf>,
    update: Option<String>,
}

pub struct ManagerApp {
    lang: Lang,
    install: Option<GameInstall>,
    state: State,
    tab: Tab,
    loader_state: LoaderState,
    health: Health,
    game_version: Option<String>,
    game_running: bool,
    game_updated_from: Option<String>,
    last_poll: Instant,
    toast: Option<(String, bool, Instant)>,
    confirm: Option<String>,
    busy: Option<String>,
    path_edit: String,
    zip_edit: String,
    profile_edit: String,
    catalog_edit: String,
    key_edit: String,
    catalog: Option<Catalog>,
    /// The catalog was asked for once in this session, by the tab itself or by the player.
    catalog_asked: bool,
    nexus_user: Option<NexusUser>,
    nexus_mods: Vec<NexusMod>,
    updates: HashMap<String, String>,
    log_text: String,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    screenshot: Option<PathBuf>,
    frames: u32,
}

pub fn run(opts: StartOptions) -> Result<(), String> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("DoW4 Mod Manager")
        .with_inner_size([1060.0, 700.0])
        .with_min_inner_size([880.0, 560.0])
        .with_drag_and_drop(true);
    let viewport = match window_icon() {
        Some(icon) => viewport.with_icon(std::sync::Arc::new(icon)),
        None => viewport,
    };
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "dow4mm",
        options,
        Box::new(move |cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(ManagerApp::new(opts)))
        }),
    )
    .map_err(|e| e.to_string())
}

/// The icon shown in the title bar and on the taskbar, decoded from the PNG built into the exe.
fn window_icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../assets/icon.png")[..]));
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(info.buffer_size());
    let is_rgba8 = info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight;
    is_rgba8.then(|| egui::IconData { rgba, width: info.width, height: info.height })
}

fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = PANEL;
    v.extreme_bg_color = Color32::from_rgb(0x10, 0x12, 0x16);
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = Color32::from_rgb(0x2f, 0x4a, 0x6b);
    v.selection.stroke = Stroke::new(1.0_f32, BLUE);
    v.hyperlink_color = BLUE;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(6);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    v.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2a, 0x2f, 0x3a);
    v.widgets.inactive.bg_fill = Color32::from_rgb(0x2a, 0x2f, 0x3a);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x35, 0x3b, 0x49);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(0x3f, 0x46, 0x56);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles.insert(TextStyle::Body, FontId::new(15.0, Proportional));
        s.text_styles.insert(TextStyle::Button, FontId::new(15.0, Proportional));
        s.text_styles.insert(TextStyle::Small, FontId::new(12.5, Proportional));
        s.text_styles.insert(TextStyle::Heading, FontId::new(19.0, Proportional));
        s.spacing.item_spacing = Vec2::new(8.0, 8.0);
        s.spacing.button_padding = Vec2::new(12.0, 6.0);
        s.spacing.interact_size.y = 30.0;
    });
}

fn open_external(target: &str) {
    let _ = std::process::Command::new("explorer").arg(target).spawn();
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// A filled circle, painted so that it does not depend on the font having the glyph.
fn dot(ui: &mut egui::Ui, color: Color32, radius: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(radius * 2.0 + 4.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), radius, color);
}

/// "1 file" / "3 files", "1 файл" / "3 файла" / "5 файлов".
fn count_files(lang: Lang, n: usize) -> String {
    let word = match lang {
        Lang::En => if n == 1 { "file" } else { "files" },
        Lang::Ru => match (n % 10, n % 100) {
            (1, r) if r != 11 => "файл",
            (2..=4, r) if !(12..=14).contains(&r) => "файла",
            _ => "файлов",
        },
    };
    format!("{n} {word}")
}

fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED).small()
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 10))
}

fn banner(ui: &mut egui::Ui, color: Color32, text: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(mix(CARD, color, 0.14))
        .stroke(Stroke::new(1.0_f32, mix(LINE, color, 0.5)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                dot(ui, color, 4.0);
                ui.add(egui::Label::new(RichText::new(text).color(TEXT)).wrap());
                ui.with_layout(Layout::right_to_left(Align::Center), add);
            });
        });
}

fn accent_button(text: &str, color: Color32) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text.to_owned()).color(Color32::from_rgb(0x12, 0x14, 0x18)).strong()).fill(color)
}

/// An on/off switch. Returns the response; the caller flips the value on click.
fn switch(ui: &mut egui::Ui, on: bool, enabled: bool) -> egui::Response {
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), sense);
    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool(resp.id, on);
        let mut track = mix(Color32::from_rgb(0x3a, 0x40, 0x4e), GREEN, t);
        if !enabled {
            track = mix(track, CARD, 0.55);
        }
        ui.painter().rect_filled(rect, CornerRadius::same(11), track);
        let x = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), t);
        ui.painter().circle_filled(egui::pos2(x, rect.center().y), 8.0, if enabled { Color32::WHITE } else { MUTED });
    }
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// A button that asks once more before it fires. `key` identifies it among the others.
fn confirm_button(ui: &mut egui::Ui, pending: &mut Option<String>, key: &str, label: &str, sure: &str) -> bool {
    if pending.as_deref() == Some(key) {
        if ui.add(accent_button(sure, RED)).clicked() {
            *pending = None;
            return true;
        }
    } else if ui.button(label).clicked() {
        *pending = Some(key.to_string());
    }
    false
}

/// Room for the buttons to the right of a mod in a list, in the longer of the two languages.
const ENTRY_BUTTONS: f32 = 240.0;

impl ManagerApp {
    fn new(opts: StartOptions) -> Self {
        // A folder passed with --game is used or rejected, never replaced by the auto-detected game.
        let install = match opts.game.as_deref() {
            Some(path) => GameInstall::from_any(path),
            None => paths::detect(),
        };
        let state = install.as_ref().map(State::load).unwrap_or_default();
        let lang_code = opts.lang.clone().or_else(|| state.lang.clone()).or_else(paths::system_language).unwrap_or_else(|| "en".into());
        let tab = match opts.tab.as_deref() {
            Some("browse") => Tab::Browse,
            Some("profiles") => Tab::Profiles,
            Some("loader") => Tab::Loader,
            Some("log") => Tab::Log,
            Some("settings") => Tab::Settings,
            _ => Tab::Mods,
        };
        let (tx, rx) = channel();
        let mut app = Self {
            lang: Lang::from_code(&lang_code),
            path_edit: install.as_ref().map(|i| i.root.to_string_lossy().into_owned()).unwrap_or_default(),
            catalog_edit: state.catalog_url.clone().unwrap_or_else(|| net::DEFAULT_CATALOG_URL.to_string()),
            key_edit: String::new(),
            install,
            state,
            tab,
            loader_state: LoaderState::NotInstalled,
            health: Health::default(),
            game_version: None,
            game_running: false,
            game_updated_from: None,
            last_poll: Instant::now(),
            toast: None,
            confirm: None,
            busy: None,
            zip_edit: String::new(),
            profile_edit: String::new(),
            catalog: None,
            catalog_asked: false,
            nexus_user: None,
            nexus_mods: Vec::new(),
            updates: HashMap::new(),
            log_text: String::new(),
            tx,
            rx,
            screenshot: opts.screenshot,
            frames: 0,
        };
        app.refresh();
        app
    }

    fn t<'a>(&self, en: &'a str, ru: &'a str) -> &'a str {
        self.lang.t(en, ru)
    }

    fn ok(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), false, Instant::now()));
    }

    fn fail(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), true, Instant::now()));
    }

    fn save(&mut self) {
        if let Some(install) = self.install.clone() {
            if let Err(e) = self.state.save(&install) {
                self.fail(e);
            }
        }
    }

    /// Re-read everything from disk. Writes only when there is something new to remember.
    fn refresh(&mut self) {
        let Some(install) = self.install.clone() else { return };
        let adopted = mods::adopt_unmanaged(&install, &mut self.state);
        self.loader_state = loader::state(&install);
        self.health = loader::health(&install);
        self.game_running = install.is_game_running();
        self.game_version = install.game_version();
        self.log_text = loader::read_log_tail(&install, 256 * 1024).unwrap_or_default();
        let has_state_file = install.state_file().is_file();
        let mut dirty = adopted > 0;
        if self.game_version != self.state.last_game_version {
            if self.state.last_game_version.is_some() {
                self.game_updated_from = self.state.last_game_version.clone();
            }
            self.state.last_game_version = self.game_version.clone();
            dirty |= has_state_file;
        }
        if dirty {
            self.save();
        }
        self.recompute_catalog_updates();
    }

    fn recompute_catalog_updates(&mut self) {
        let Some(catalog) = &self.catalog else { return };
        for m in self.state.plugins() {
            let entry = catalog.mods.iter().find(|c| match &m.source {
                ModSource::Catalog { catalog_id } => &c.id == catalog_id,
                _ => m.nexus_id.is_some() && c.nexus_id == m.nexus_id,
            });
            if let Some(c) = entry {
                if !net::same_version(&c.version, &m.version) {
                    self.updates.insert(m.id.clone(), c.version.clone());
                } else {
                    self.updates.remove(&m.id);
                }
            }
        }
    }

    fn spawn(&mut self, ctx: &egui::Context, label: impl Into<String>, job: impl FnOnce(&dyn Fn(String)) -> Msg + Send + 'static) {
        self.busy = Some(label.into());
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let (ptx, pctx) = (tx.clone(), ctx.clone());
            let progress = move |text: String| {
                let _ = ptx.send(Msg::Progress(text));
                pctx.request_repaint();
            };
            let msg = job(&progress);
            let _ = tx.send(msg);
            ctx.request_repaint();
        });
    }

    fn pump_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Progress(text) => {
                    self.busy = Some(text);
                    continue;
                }
                Msg::Catalog(Ok(catalog)) => {
                    self.ok(format!("{}: {}", self.t("Catalog loaded, mods", "Каталог загружен, модов"), catalog.mods.len()));
                    self.catalog = Some(catalog);
                    self.recompute_catalog_updates();
                }
                Msg::Downloaded(Ok((path, opts))) => {
                    self.install_archive(&path, opts);
                    let _ = std::fs::remove_file(&path);
                    if let Some(install) = &self.install {
                        paths::prune_empty_dirs(&install.downloads_dir(), &install.manager_dir());
                    }
                }
                Msg::NeedBrowser(mod_id, reason) => {
                    open_external(&net::nexus_files_url(mod_id));
                    let hint = self.t("The mod's page is open in your browser: download the file there and drop it here.", "Страница мода открыта в браузере: скачайте файл там и перетащите его сюда.");
                    self.fail(format!("{reason}. {hint}"));
                }
                Msg::NexusUser(Ok(user)) => {
                    let kind = if user.is_premium { "Premium" } else { self.t("free account", "бесплатный аккаунт") };
                    self.ok(format!("Nexus Mods: {} ({kind})", user.name));
                    self.nexus_user = Some(user);
                }
                Msg::NexusList(Ok(list)) => self.nexus_mods = list.into_iter().filter(|m| m.available != Some(false)).collect(),
                Msg::Updates(found, errors) => {
                    let n = found.len();
                    self.updates.extend(found);
                    if let Some(e) = errors.first() {
                        self.fail(e.clone());
                    } else if n == 0 {
                        self.ok(self.t("Everything is up to date", "Обновлений нет").to_string());
                    } else {
                        self.ok(format!("{}: {n}", self.t("Updates available", "Доступно обновлений")));
                    }
                }
                Msg::Catalog(Err(e)) | Msg::Downloaded(Err(e)) | Msg::NexusUser(Err(e)) | Msg::NexusList(Err(e)) => self.fail(e),
            }
            self.busy = None;
        }
    }

    fn install_archive(&mut self, path: &Path, opts: InstallOptions) {
        let Some(install) = self.install.clone() else { return };
        match installer::install_archive(&install, &mut self.state, path, opts) {
            Ok(report) => {
                self.updates.remove(&report.id);
                let mut msg = match (report.kind, report.updated) {
                    (ModKind::Loader, _) => self.t("BepInEx installed. The first game launch will take a few minutes while it prepares.", "BepInEx установлен. Первый запуск игры займёт несколько минут: он готовит файлы.").to_string(),
                    (_, true) => format!("{} {} → {}", self.t("Updated", "Обновлён"), report.name, report.version),
                    (_, false) => format!("{} {} {} ({})", self.t("Installed", "Установлен"), report.name, report.version.trim_start_matches('?'), count_files(self.lang, report.written)),
                };
                if report.kind == ModKind::Plugin && loader::state(&install) == LoaderState::NotInstalled {
                    msg.push_str(self.t(" It will not load until BepInEx is installed.", " Он не заработает, пока не установлен BepInEx."));
                }
                self.ok(msg);
            }
            Err(e) => self.fail(e),
        }
        self.save();
        self.refresh();
    }

    fn set_game_path(&mut self, text: &str) {
        let path = PathBuf::from(text.trim().trim_matches('"'));
        match GameInstall::from_any(&path) {
            Some(install) => {
                if let Err(e) = paths::write_portable_game_path(&install.root) {
                    self.fail(e);
                }
                self.state = State::load(&install);
                self.path_edit = install.root.to_string_lossy().into_owned();
                self.install = Some(install);
                self.updates.clear();
                self.refresh();
            }
            None => self.fail(self.t("DawnOfWar4.exe was not found in that folder", "В этой папке нет DawnOfWar4.exe").to_string()),
        }
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::SetLang(lang) => {
                self.lang = lang;
                self.state.lang = Some(lang.code().to_string());
                if self.install.as_ref().is_some_and(|i| i.state_file().is_file()) {
                    self.save();
                }
                return;
            }
            Action::SetGamePath(path) => return self.set_game_path(&path),
            Action::Open(target) => return open_external(&target),
            Action::GoTo(tab) => {
                self.tab = tab;
                return;
            }
            Action::DismissGameUpdate => {
                self.game_updated_from = None;
                return;
            }
            Action::Refresh => {
                self.refresh();
                return;
            }
            _ => {}
        }
        let Some(install) = self.install.clone() else { return };
        let changes_game = matches!(
            action,
            Action::Toggle(..) | Action::Uninstall(_) | Action::InstallZip(_) | Action::SetActive(_) | Action::ApplyProfile(_)
                | Action::FixCfg | Action::PurgeAll | Action::InstallCatalog(_) | Action::InstallLoaderFromCatalog | Action::NexusInstall(..) | Action::UpdateMod(_)
        );
        if changes_game && install.is_game_running() {
            self.game_running = true;
            self.fail(self.t("Close the game first: its files are in use.", "Сначала закройте игру: её файлы заняты.").to_string());
            return;
        }
        let key = self.state.nexus_api_key.clone();
        match action {
            Action::Toggle(id, on) => {
                if let Err(e) = mods::set_enabled(&install, &mut self.state, &id, on) {
                    self.fail(e);
                }
                self.save();
                self.refresh();
            }
            Action::Uninstall(id) => {
                let name = self.state.find(&id).map(|m| m.name.clone()).unwrap_or_default();
                match mods::uninstall(&install, &mut self.state, &id) {
                    Ok(()) => self.ok(format!("{}: {name}", self.t("Removed", "Удалён"))),
                    Err(e) => self.fail(e),
                }
                self.updates.remove(&id);
                self.save();
                self.refresh();
            }
            Action::InstallZip(path) => self.install_archive(&path, InstallOptions::default()),
            Action::SetActive(on) => {
                match loader::set_active(&install, on) {
                    Ok(()) if on => self.ok(self.t("Mods are on.", "Моды включены.").to_string()),
                    Ok(()) => self.ok(self.t("Mods are off: the game will start unmodified.", "Моды выключены: игра запустится чистой.").to_string()),
                    Err(e) => self.fail(e),
                }
                self.refresh();
            }
            Action::Launch => open_external(&format!("steam://rungameid/{}", paths::STEAM_APP_ID)),
            Action::SaveProfile(name) => {
                mods::snapshot_profile(&mut self.state, name.trim());
                self.profile_edit.clear();
                self.save();
            }
            Action::ApplyProfile(name) => {
                match mods::apply_profile(&install, &mut self.state, &name) {
                    Ok(n) => self.ok(format!("{} «{name}»: {} {n}", self.t("Profile", "Профиль"), self.t("mods switched", "переключено модов"))),
                    Err(e) => self.fail(e),
                }
                self.save();
                self.refresh();
            }
            Action::DeleteProfile(name) => {
                self.state.profiles.retain(|p| p.name != name);
                self.save();
            }
            Action::FixCfg => {
                match loader::ensure_unity_log_listening_off(&install) {
                    Ok(_) => self.ok(self.t("Config fixed.", "Конфиг исправлен.").to_string()),
                    Err(e) => self.fail(e),
                }
                self.refresh();
            }
            Action::PurgeAll => {
                match loader::purge_all(&install, &mut self.state) {
                    Ok(()) => self.ok(self.t("The game folder is back to stock.", "Папка игры возвращена к чистому виду.").to_string()),
                    Err(e) => self.fail(e),
                }
                self.updates.clear();
                self.nexus_user = None;
                self.refresh();
            }
            Action::FetchCatalog => {
                let src = self.catalog_edit.trim().to_string();
                if src.is_empty() {
                    return self.fail(self.t("Enter the catalog address first.", "Сначала укажите адрес каталога.").to_string());
                }
                self.catalog_asked = true;
                // Only an address of the player's own is worth remembering.
                let own = (src != net::DEFAULT_CATALOG_URL).then(|| src.clone());
                if self.state.catalog_url != own {
                    self.state.catalog_url = own;
                    self.save();
                }
                self.spawn(ctx, self.t("Loading the catalog…", "Загружаю каталог…").to_string(), move |_| Msg::Catalog(net::fetch_catalog(&src)));
            }
            Action::InstallCatalog(index) => {
                let Some(cm) = self.catalog.as_ref().and_then(|c| c.mods.get(index)).cloned() else { return };
                let dest = install.downloads_dir();
                let label = format!("{} {}…", self.t("Downloading", "Скачиваю"), cm.name);
                self.spawn(ctx, label.clone(), move |progress| {
                    let mut last = Instant::now();
                    let result = net::download(&cm.download_url, &dest, cm.sha256.as_deref(), |done, total| {
                        if last.elapsed() > Duration::from_millis(150) {
                            last = Instant::now();
                            progress(progress_text(&label, done, total));
                        }
                    });
                    let opts = InstallOptions {
                        name: Some(cm.name.clone()),
                        version: Some(cm.version.clone()),
                        nexus_id: cm.nexus_id,
                        source: ModSource::Catalog { catalog_id: cm.id.clone() },
                    };
                    Msg::Downloaded(result.map(|path| (path, opts)))
                });
            }
            Action::InstallLoaderFromCatalog => {
                // Always NVG's catalog: a custom catalog in the browse tab need not carry the loader.
                let src = net::DEFAULT_CATALOG_URL.to_string();
                let dest = install.downloads_dir();
                let label = format!("{} BepInEx…", self.t("Downloading", "Скачиваю"));
                self.spawn(ctx, label.clone(), move |progress| {
                    let catalog = match net::fetch_catalog(&src) {
                        Ok(c) => c,
                        Err(e) => return Msg::Downloaded(Err(e)),
                    };
                    let Some(cm) = catalog.mods.into_iter().find(|m| m.id == net::LOADER_CATALOG_ID) else {
                        return Msg::Downloaded(Err(format!("the catalog has no {} entry", net::LOADER_CATALOG_ID)));
                    };
                    let mut last = Instant::now();
                    let result = net::download(&cm.download_url, &dest, cm.sha256.as_deref(), |done, total| {
                        if last.elapsed() > Duration::from_millis(150) {
                            last = Instant::now();
                            progress(progress_text(&label, done, total));
                        }
                    });
                    let opts = InstallOptions {
                        name: Some(cm.name.clone()),
                        version: Some(cm.version.clone()),
                        nexus_id: None,
                        source: ModSource::Catalog { catalog_id: cm.id.clone() },
                    };
                    Msg::Downloaded(result.map(|path| (path, opts)))
                });
            }
            Action::SaveNexusKey => {
                let new_key = self.key_edit.trim().to_string();
                if new_key.is_empty() {
                    return;
                }
                self.key_edit.clear();
                self.state.nexus_api_key = Some(new_key.clone());
                self.save();
                self.spawn(ctx, self.t("Checking the key…", "Проверяю ключ…").to_string(), move |_| Msg::NexusUser(net::nexus_validate(&new_key)));
            }
            Action::ForgetNexusKey => {
                self.state.nexus_api_key = None;
                self.nexus_user = None;
                self.nexus_mods.clear();
                self.save();
            }
            Action::NexusList(kind) => {
                let Some(key) = key else { return };
                self.spawn(ctx, self.t("Asking Nexus Mods…", "Запрашиваю Nexus Mods…").to_string(), move |_| Msg::NexusList(net::nexus_list(&key, kind)));
            }
            Action::NexusInstall(mod_id, name) => {
                let Some(key) = key else {
                    return open_external(&net::nexus_files_url(mod_id));
                };
                let dest = install.downloads_dir();
                let label = format!("{} {name}…", self.t("Downloading", "Скачиваю"));
                self.spawn(ctx, label.clone(), move |progress| {
                    let file = match net::nexus_latest_file(&key, mod_id) {
                        Ok(f) => f,
                        Err(e) => return Msg::Downloaded(Err(e)),
                    };
                    let link = match net::nexus_download_link(&key, mod_id, file.file_id) {
                        Ok(l) => l,
                        Err(e) if e.contains("Premium") => return Msg::NeedBrowser(mod_id, e),
                        Err(e) => return Msg::Downloaded(Err(e)),
                    };
                    let mut last = Instant::now();
                    let result = net::download(&link, &dest, None, |done, total| {
                        if last.elapsed() > Duration::from_millis(150) {
                            last = Instant::now();
                            progress(progress_text(&label, done, total));
                        }
                    });
                    let opts = InstallOptions { name: Some(name.clone()), version: file.version.clone(), nexus_id: Some(mod_id), source: ModSource::Nexus };
                    Msg::Downloaded(result.map(|path| (path, opts)))
                });
            }
            Action::CheckUpdates => {
                self.recompute_catalog_updates();
                let Some(key) = key else {
                    return self.fail(self.t("Updates from Nexus need your API key (Settings).", "Для проверки обновлений на Nexus нужен ваш API-ключ (Настройки).").to_string());
                };
                let wanted: Vec<(String, u32, String)> = self.state.plugins().filter_map(|m| Some((m.id.clone(), m.nexus_id?, m.version.clone()))).collect();
                self.spawn(ctx, self.t("Checking for updates…", "Проверяю обновления…").to_string(), move |_| {
                    let (mut found, mut errors) = (HashMap::new(), Vec::new());
                    for (id, nexus_id, version) in wanted {
                        match net::nexus_mod(&key, nexus_id) {
                            Ok(info) => {
                                if let Some(latest) = info.version.filter(|v| !net::same_version(v, &version)) {
                                    found.insert(id, latest);
                                }
                            }
                            Err(e) => errors.push(e),
                        }
                    }
                    Msg::Updates(found, errors)
                });
            }
            Action::UpdateMod(id) => {
                let Some(m) = self.state.find(&id).cloned() else { return };
                let in_catalog = self.catalog.as_ref().and_then(|c| {
                    c.mods.iter().position(|cm| matches!(&m.source, ModSource::Catalog { catalog_id } if catalog_id == &cm.id) || (m.nexus_id.is_some() && cm.nexus_id == m.nexus_id))
                });
                match (in_catalog, m.nexus_id) {
                    (Some(index), _) => self.apply(ctx, Action::InstallCatalog(index)),
                    (None, Some(nexus_id)) => self.apply(ctx, Action::NexusInstall(nexus_id, m.name)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // ---- drawing ---------------------------------------------------------------------

    fn draw_header(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::symmetric(18, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("DoW4 Mod Manager").size(20.0).strong());
                    if let Some(v) = &self.game_version {
                        let short: Vec<&str> = v.split('.').take(2).collect();
                        ui.add_space(6.0);
                        ui.label(muted(format!("{} {}", self.t("game", "игра"), short.join("."))));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (lang, label) in [(Lang::En, "EN"), (Lang::Ru, "RU")] {
                            if ui.selectable_label(self.lang == lang, label).clicked() {
                                actions.push(Action::SetLang(lang));
                            }
                        }
                        if ui.button(self.t("Refresh", "Обновить")).clicked() {
                            actions.push(Action::Refresh);
                        }
                    });
                });
            });
    }

    fn draw_status(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let (color, title, subtitle) = match self.loader_state {
            LoaderState::Active => (AMBER, self.t("MODS ARE ON", "МОДЫ ВКЛЮЧЕНЫ"), self.t("Switch them off before multiplayer so you do not fall out of sync.", "Перед мультиплеером выключите их, чтобы не словить рассинхрон.")),
            LoaderState::Off => (GREEN, self.t("CLEAN GAME", "ЧИСТАЯ ИГРА"), self.t("Mods are off as a whole. Nothing is deleted: one click brings them back.", "Все моды выключены разом. Ничего не удалено: вернуть можно одним кликом.")),
            LoaderState::NotInstalled => (MUTED, self.t("NO MOD LOADER", "НЕТ ЗАГРУЗЧИКА МОДОВ"), self.t("The game runs unmodified. Install BepInEx to use mods.", "Игра запускается чистой. Чтобы моды работали, установите BepInEx.")),
        };
        egui::TopBottomPanel::top("status")
            .frame(egui::Frame::new().fill(mix(PANEL, color, 0.12)).inner_margin(Margin::symmetric(18, 12)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, color, 8.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(title).size(17.0).strong().color(color));
                        ui.label(muted(subtitle));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(accent_button(self.t("▶  Play", "▶  Играть"), BLUE).min_size(Vec2::new(110.0, 36.0))).clicked() {
                            actions.push(Action::Launch);
                        }
                        ui.add_enabled_ui(!self.game_running, |ui| match self.loader_state {
                            LoaderState::Active => {
                                if ui.add(accent_button(self.t("Switch all mods off", "Выключить все моды"), GREEN).min_size(Vec2::new(0.0, 36.0))).clicked() {
                                    actions.push(Action::SetActive(false));
                                }
                            }
                            LoaderState::Off => {
                                if ui.add(accent_button(self.t("Switch mods on", "Включить моды"), AMBER).min_size(Vec2::new(0.0, 36.0))).clicked() {
                                    actions.push(Action::SetActive(true));
                                }
                            }
                            LoaderState::NotInstalled => {
                                if ui.add(egui::Button::new(self.t("Install BepInEx…", "Установить BepInEx…")).min_size(Vec2::new(0.0, 36.0))).clicked() {
                                    actions.push(Action::GoTo(Tab::Loader));
                                }
                            }
                        });
                        if self.game_running {
                            ui.label(RichText::new(self.t("The game is running", "Игра запущена")).color(AMBER));
                        }
                    });
                });
            });
    }

    fn draw_footer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer")
            .frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::symmetric(18, 7)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if let Some(busy) = &self.busy {
                        ui.add(egui::Spinner::new().size(14.0));
                        ui.label(RichText::new(busy).color(BLUE));
                    } else if let Some((text, is_error, at)) = &self.toast {
                        if at.elapsed() < Duration::from_secs(if *is_error { 30 } else { 10 }) {
                            ui.add(egui::Label::new(RichText::new(text).color(if *is_error { RED } else { GREEN })).truncate());
                        }
                    } else if let Some(install) = &self.install {
                        ui.label(muted(install.root.to_string_lossy()));
                    }
                });
            });
    }

    fn draw_nav(&mut self, ctx: &egui::Context) {
        let plugin_count = self.state.plugins().count();
        let update_count = self.updates.len();
        let items = [
            (Tab::Mods, format!("{}  {plugin_count}", self.t("Mods", "Моды"))),
            (Tab::Browse, self.t("Get mods", "Найти моды").to_string()),
            (Tab::Profiles, self.t("Profiles", "Профили").to_string()),
            (Tab::Loader, "BepInEx".to_string()),
            (Tab::Log, self.t("Log", "Журнал").to_string()),
            (Tab::Settings, self.t("Settings", "Настройки").to_string()),
        ];
        egui::SidePanel::left("nav")
            .exact_width(168.0)
            .resizable(false)
            .frame(egui::Frame::new().fill(PANEL).inner_margin(Margin::symmetric(10, 14)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (tab, label) in items {
                    let selected = self.tab == tab;
                    let text = RichText::new(label).size(15.5).color(if selected { TEXT } else { MUTED });
                    let button = egui::Button::new(text)
                        .fill(if selected { CARD } else { Color32::TRANSPARENT })
                        .min_size(Vec2::new(ui.available_width(), 34.0));
                    if ui.add(button).clicked() {
                        self.tab = tab;
                        self.confirm = None;
                    }
                }
                if update_count > 0 {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("{}: {update_count}", self.t("Updates", "Обновления"))).color(AMBER).small());
                }
            });
    }

    fn rows(&self) -> Vec<ModRow> {
        let Some(install) = &self.install else { return Vec::new() };
        self.state
            .plugins()
            .map(|m| {
                let source = match &m.source {
                    ModSource::Local => self.t("from an archive", "из архива").to_string(),
                    ModSource::Manual => self.t("installed by hand", "поставлен вручную").to_string(),
                    ModSource::Catalog { .. } => self.t("catalog", "каталог").to_string(),
                    ModSource::Nexus => "Nexus".to_string(),
                };
                let nexus = m.nexus_id.map(|n| format!(" · Nexus #{n}")).unwrap_or_default();
                ModRow {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    detail: format!("{}{source}{nexus} · {}", if m.version == "?" { String::new() } else { format!("v{} · ", m.version) }, count_files(self.lang, m.files.len())),
                    enabled: m.enabled,
                    status: mods::status(install, m),
                    nexus_id: m.nexus_id,
                    folder: m.files.first().and_then(|f| install.abs(f).parent().map(Path::to_path_buf)).filter(|_| m.enabled),
                    update: self.updates.get(&m.id).cloned(),
                }
            })
            .collect()
    }

    fn tab_mods(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        if self.loader_state == LoaderState::NotInstalled {
            let text = self.t("Mods need the BepInEx loader. Without it the game ignores them.", "Модам нужен загрузчик BepInEx. Без него игра их не увидит.");
            let label = self.t("Install BepInEx", "Установить BepInEx");
            banner(ui, AMBER, text, |ui| {
                if ui.button(label).clicked() {
                    actions.push(Action::GoTo(Tab::Loader));
                }
            });
        }
        if let Some(old) = self.game_updated_from.clone() {
            let text = format!(
                "{} ({old} → {}). {}",
                self.t("The game was updated", "Игра обновилась"),
                self.game_version.clone().unwrap_or_default(),
                self.t("The next launch will be slow while BepInEx rebuilds its files, and some mods may stop working.", "Следующий запуск будет долгим, пока BepInEx пересобирает файлы; часть модов может перестать работать.")
            );
            let label = self.t("Got it", "Понятно");
            banner(ui, AMBER, &text, |ui| {
                if ui.button(label).clicked() {
                    actions.push(Action::DismissGameUpdate);
                }
            });
        }

        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.t("Drop a mod's .zip or .7z onto this window, or paste its path:", "Перетащите .zip или .7z с модом в это окно или вставьте путь:"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can = !self.zip_edit.trim().is_empty() && !self.game_running;
                    if ui.add_enabled(can, egui::Button::new(self.t("Install", "Установить"))).clicked() {
                        actions.push(Action::InstallZip(PathBuf::from(self.zip_edit.trim().trim_matches('"'))));
                        self.zip_edit.clear();
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.zip_edit).desired_width(ui.available_width()).hint_text(RichText::new("C:\\Downloads\\mod.zip").color(HINT)));
                });
            });
        });

        let rows = self.rows();
        ui.horizontal(|ui| {
            let on = rows.iter().filter(|r| r.enabled).count();
            ui.label(muted(format!("{}: {} · {}: {on}", self.t("Installed", "Установлено"), rows.len(), self.t("switched on", "включено"))));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(self.busy.is_none(), egui::Button::new(self.t("Check for updates", "Проверить обновления"))).clicked() {
                    actions.push(Action::CheckUpdates);
                }
            });
        });

        if rows.is_empty() {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(self.t("No mods yet", "Модов пока нет")).size(18.0).color(MUTED));
                ui.label(muted(self.t("Drop an archive here or open «Get mods».", "Перетащите сюда архив или откройте «Найти моды».")));
            });
            return;
        }
        let editable = !self.game_running;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for row in &rows {
                card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if switch(ui, row.enabled, editable).clicked() {
                            actions.push(Action::Toggle(row.id.clone(), !row.enabled));
                        }
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(RichText::new(&row.name).size(16.0).strong().color(if row.enabled { TEXT } else { MUTED }));
                            ui.label(muted(&row.detail));
                            if let ModStatus::Broken { missing } = row.status {
                                ui.label(RichText::new(format!("{}: {missing}", self.t("Files missing, reinstall the mod", "Пропали файлы, переустановите мод"))).color(RED).small());
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(editable, |ui| {
                                let (label, sure) = (self.t("Remove", "Удалить"), self.t("Remove for good?", "Точно удалить?"));
                                if confirm_button(ui, &mut self.confirm, &format!("rm:{}", row.id), label, sure) {
                                    actions.push(Action::Uninstall(row.id.clone()));
                                }
                            });
                            if let Some(folder) = &row.folder {
                                if ui.button(self.t("Folder", "Папка")).clicked() {
                                    actions.push(Action::Open(folder.to_string_lossy().into_owned()));
                                }
                            }
                            if let Some(nexus_id) = row.nexus_id {
                                if ui.button("Nexus").clicked() {
                                    actions.push(Action::Open(net::nexus_mod_url(nexus_id)));
                                }
                            }
                            if let Some(latest) = &row.update {
                                let label = format!("{} {latest}", self.t("Update to", "Обновить до"));
                                if ui.add_enabled(editable && self.busy.is_none(), accent_button(&label, AMBER)).clicked() {
                                    actions.push(Action::UpdateMod(row.id.clone()));
                                }
                            }
                        });
                    });
                });
            }
        });
    }

    fn tab_browse(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let idle = self.busy.is_none() && !self.game_running;
        // The list is there when the tab opens; "Load" asks again or takes another address.
        if !self.catalog_asked && self.busy.is_none() && !self.catalog_edit.trim().is_empty() {
            self.catalog_asked = true;
            actions.push(Action::FetchCatalog);
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading(self.t("Mod catalog", "Каталог модов"));
            ui.label(muted(self.t(
                "Install in one click, no account needed. This is the NVG Games catalog; paste another address (or a file path) to use a different one.",
                "Ставьте моды в один клик, без аккаунта. Это каталог NVG Games; чтобы открыть другой, вставьте его адрес (или путь к файлу).",
            )));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(self.busy.is_none(), egui::Button::new(self.t("Load", "Загрузить"))).clicked() {
                        actions.push(Action::FetchCatalog);
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.catalog_edit).desired_width(ui.available_width()).hint_text(RichText::new("https://…/catalog.json").color(HINT)));
                });
            });
            if let Some(catalog) = self.catalog.clone() {
                for (index, cm) in catalog.mods.iter().enumerate() {
                    let installed = self.state.mods.iter().find(|m| matches!(&m.source, ModSource::Catalog { catalog_id } if catalog_id == &cm.id) || (cm.nexus_id.is_some() && m.nexus_id == cm.nexus_id));
                    let installed_version = installed.map(|m| m.version.clone());
                    card().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                // The description wraps before the buttons on the right.
                                ui.set_max_width((ui.available_width() - ENTRY_BUTTONS).max(200.0));
                                ui.label(RichText::new(&cm.name).size(16.0).strong());
                                let by = if cm.author.is_empty() { String::new() } else { format!(" · {}", cm.author) };
                                let v = if cm.version.starts_with(|c: char| c.is_ascii_digit()) { "v" } else { "" };
                                ui.label(muted(format!("{v}{}{by}", cm.version)));
                                let text = self.t(&cm.description, if cm.description_ru.is_empty() { &cm.description } else { &cm.description_ru });
                                if !text.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(text).color(MUTED)).wrap());
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                match &installed_version {
                                    Some(v) if net::same_version(v, &cm.version) => {
                                        ui.label(RichText::new(self.t("Installed", "Установлен")).color(GREEN));
                                    }
                                    Some(_) => {
                                        if ui.add_enabled(idle, accent_button(self.t("Update", "Обновить"), AMBER)).clicked() {
                                            actions.push(Action::InstallCatalog(index));
                                        }
                                    }
                                    None => {
                                        if ui.add_enabled(idle, accent_button(self.t("Install", "Установить"), BLUE)).clicked() {
                                            actions.push(Action::InstallCatalog(index));
                                        }
                                    }
                                }
                                if let Some(home) = &cm.homepage {
                                    if ui.button(self.t("Page", "Страница")).clicked() {
                                        actions.push(Action::Open(home.clone()));
                                    }
                                }
                            });
                        });
                    });
                }
            }

            ui.add_space(14.0);
            ui.heading("Nexus Mods");
            if self.state.nexus_api_key.is_none() {
                ui.label(muted(self.t(
                    "Add your personal Nexus Mods API key in Settings to browse mods and check for updates here. One-click download works for Premium accounts; for the rest the mod's page opens in the browser.",
                    "Добавьте в настройках личный API-ключ Nexus Mods, чтобы смотреть моды и проверять обновления прямо здесь. Скачивание в один клик работает у Premium; остальным откроется страница мода в браузере.",
                )));
                ui.horizontal(|ui| {
                    if ui.button(self.t("Open Settings", "Открыть настройки")).clicked() {
                        actions.push(Action::GoTo(Tab::Settings));
                    }
                    if ui.button(self.t("Open Nexus Mods in the browser", "Открыть Nexus Mods в браузере")).clicked() {
                        actions.push(Action::Open(format!("https://www.nexusmods.com/games/{}/mods", net::NEXUS_GAME)));
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                for (kind, label) in [("trending", self.t("Trending", "В тренде")), ("latest_added", self.t("New", "Новые")), ("latest_updated", self.t("Recently updated", "Недавно обновлённые"))] {
                    if ui.add_enabled(self.busy.is_none(), egui::Button::new(label)).clicked() {
                        actions.push(Action::NexusList(kind));
                    }
                }
            });
            let premium = self.nexus_user.as_ref().is_some_and(|u| u.is_premium);
            for nm in self.nexus_mods.clone() {
                let name = nm.name.clone().unwrap_or_else(|| format!("#{}", nm.mod_id));
                let installed = self.state.mods.iter().any(|m| m.nexus_id == Some(nm.mod_id));
                card().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.set_max_width((ui.available_width() - ENTRY_BUTTONS).max(200.0));
                            ui.label(RichText::new(&name).size(16.0).strong());
                            let mut line = format!("v{}", nm.version.clone().unwrap_or_else(|| "?".into()));
                            if let Some(author) = &nm.author {
                                line.push_str(&format!(" · {author}"));
                            }
                            if let Some(n) = nm.endorsement_count {
                                line.push_str(&format!(" · {n} {}", self.t("endorsements", "одобрений")));
                            }
                            ui.label(muted(line));
                            if let Some(summary) = &nm.summary {
                                ui.add(egui::Label::new(RichText::new(summary).color(MUTED)).wrap());
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if installed {
                                ui.label(RichText::new(self.t("Installed", "Установлен")).color(GREEN));
                            } else {
                                let label = if premium { self.t("Install", "Установить") } else { self.t("Download page", "Страница загрузки") };
                                if ui.add_enabled(idle, accent_button(label, BLUE)).clicked() {
                                    actions.push(if premium { Action::NexusInstall(nm.mod_id, name.clone()) } else { Action::Open(net::nexus_files_url(nm.mod_id)) });
                                }
                            }
                            if ui.button(self.t("Page", "Страница")).clicked() {
                                actions.push(Action::Open(net::nexus_mod_url(nm.mod_id)));
                            }
                        });
                    });
                });
            }
        });
    }

    fn tab_profiles(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.heading(self.t("Profiles", "Профили"));
        ui.label(muted(self.t(
            "A profile remembers which mods are switched on. Keep one set for the campaign and another for skirmish, and switch between them in one click.",
            "Профиль запоминает, какие моды включены. Держите один набор для кампании, другой для скирмиша и переключайтесь одним кликом.",
        )));
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(self.t("Save the current set as:", "Сохранить текущий набор как:"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!self.profile_edit.trim().is_empty(), egui::Button::new(self.t("Save", "Сохранить"))).clicked() {
                        actions.push(Action::SaveProfile(self.profile_edit.clone()));
                    }
                    let hint = self.lang.t("Campaign", "Кампания");
                    ui.add(egui::TextEdit::singleline(&mut self.profile_edit).desired_width(ui.available_width()).hint_text(RichText::new(hint).color(HINT)));
                });
            });
        });
        let current: Vec<String> = self.state.plugins().filter(|m| m.enabled).map(|m| m.id.clone()).collect();
        let editable = !self.game_running;
        for profile in self.state.profiles.clone() {
            let known = profile.enabled.iter().filter(|id| self.state.find(id).is_some()).count();
            let active = known == current.len() && profile.enabled.iter().filter(|id| self.state.find(id).is_some()).all(|id| current.contains(id));
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(RichText::new(&profile.name).size(16.0).strong());
                        ui.label(muted(format!("{}: {known}", self.t("mods switched on", "включённых модов"))));
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, sure) = (self.t("Delete", "Удалить"), self.t("Delete the profile?", "Удалить профиль?"));
                        if confirm_button(ui, &mut self.confirm, &format!("profile:{}", profile.name), label, sure) {
                            actions.push(Action::DeleteProfile(profile.name.clone()));
                        }
                        if active {
                            ui.label(RichText::new(self.t("Active", "Активен")).color(GREEN));
                        } else if ui.add_enabled(editable, accent_button(self.t("Apply", "Применить"), BLUE)).clicked() {
                            actions.push(Action::ApplyProfile(profile.name.clone()));
                        }
                    });
                });
            });
        }
    }

    fn check_line(&self, ui: &mut egui::Ui, ok: Option<bool>, text: &str) {
        let (mark, color) = match ok {
            Some(true) => ("✔", GREEN),
            Some(false) => ("✖", RED),
            None => ("–", MUTED),
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(mark).color(color).strong());
            ui.add(egui::Label::new(text).wrap());
        });
    }

    fn tab_loader(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading("BepInEx");
            ui.label(muted(self.t(
                "BepInEx is the loader that lets the game run mods. Dawn of War IV needs a build prepared for it: the stock one cannot read the game's code and crashes at startup.",
                "BepInEx — загрузчик, без которого игра не запускает моды. Dawn of War IV нужна сборка, подготовленная под неё: обычная не читает код игры и падает при старте.",
            )));
            let installed = self.loader_state != LoaderState::NotInstalled;
            card().show(ui, |ui| {
                let h = self.health.clone();
                self.check_line(ui, Some(installed), self.t("BepInEx is installed in the game folder", "BepInEx установлен в папку игры"));
                if installed {
                    self.check_line(ui, Some(self.loader_state == LoaderState::Active), self.t("Mods are switched on (winhttp.dll is in place)", "Моды включены (winhttp.dll на месте)"));
                    ui.horizontal(|ui| {
                        self.check_line(ui, h.unity_log_listening_off.or(Some(false)), self.t("Config: UnityLogListening = false (otherwise the game crashes at startup)", "Конфиг: UnityLogListening = false (иначе игра падает при старте)"));
                        if h.unity_log_listening_off != Some(true) && ui.add_enabled(!self.game_running, egui::Button::new(self.t("Fix", "Исправить"))).clicked() {
                            actions.push(Action::FixCfg);
                        }
                    });
                    let launch = if h.metadata_error {
                        (Some(false), self.t("Last launch: BepInEx could not read the game's code. The patched LibCpp2IL.dll is missing: reinstall the pack.", "Последний запуск: BepInEx не смог прочитать код игры. Нет пропатченного LibCpp2IL.dll: переустановите пакет."))
                    } else if h.chainloader_ok {
                        (Some(true), self.t("Last launch: mods were loaded", "Последний запуск: моды загрузились"))
                    } else if h.has_log {
                        (Some(false), self.t("Last launch: BepInEx did not get as far as loading mods (see the Log tab)", "Последний запуск: BepInEx не дошёл до загрузки модов (см. вкладку «Журнал»)"))
                    } else {
                        (None, self.t("The game has not been started with BepInEx yet", "Игра ещё не запускалась с BepInEx"))
                    };
                    self.check_line(ui, launch.0, launch.1);
                    let interop = if h.interop_ready { Some(true) } else { None };
                    self.check_line(ui, interop, self.t("Game libraries for mods are generated (done on the first launch)", "Библиотеки игры для модов сгенерированы (делается при первом запуске)"));
                }
            });

            ui.add_space(6.0);
            ui.label(RichText::new(if installed { self.t("Reinstall or update", "Переустановить или обновить") } else { self.t("How to install", "Как установить") }).strong());
            ui.label(self.t(
                "One click downloads BepInEx for Dawn of War IV from the NVG Games catalog: the official BepInEx build with the two fixes this game needs. The first game launch after that takes a few minutes and needs internet access.",
                "Один клик скачает BepInEx для Dawn of War IV из каталога NVG Games: официальную сборку BepInEx с двумя исправлениями, которые нужны этой игре. Первый запуск игры после этого займёт несколько минут и требует интернета.",
            ));
            ui.horizontal(|ui| {
                let label = if installed { self.t("Reinstall BepInEx", "Переустановить BepInEx") } else { self.t("Install BepInEx", "Установить BepInEx") };
                if ui.add_enabled(self.busy.is_none() && !self.game_running, accent_button(label, BLUE)).clicked() {
                    actions.push(Action::InstallLoaderFromCatalog);
                }
                if ui.button(self.t("Community pack on Nexus", "Пакет сообщества на Nexus")).clicked() {
                    actions.push(Action::Open(net::nexus_files_url(net::NEXUS_BEPINEX_MOD_ID)));
                }
                if self.nexus_user.as_ref().is_some_and(|u| u.is_premium) && ui.add_enabled(self.busy.is_none() && !self.game_running, egui::Button::new(self.t("Download and install (Premium)", "Скачать и установить (Premium)"))).clicked() {
                    actions.push(Action::NexusInstall(net::NEXUS_BEPINEX_MOD_ID, "BepInEx".into()));
                }
            });
            if installed {
                ui.add_space(10.0);
                ui.add_enabled_ui(!self.game_running, |ui| {
                    let (label, sure) = (self.t("Remove BepInEx", "Удалить BepInEx"), self.t("Remove BepInEx? Mods stay but stop loading.", "Удалить BepInEx? Моды останутся, но перестанут загружаться."));
                    if confirm_button(ui, &mut self.confirm, "rm-loader", label, sure) {
                        actions.push(Action::Uninstall(crate::state::LOADER_ID.to_string()));
                    }
                });
            }
        });
    }

    fn tab_log(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.heading(self.t("BepInEx log of the last launch", "Журнал BepInEx за последний запуск"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(install) = &self.install {
                    if ui.button(self.t("Open folder", "Открыть папку")).clicked() {
                        actions.push(Action::Open(install.bepinex().to_string_lossy().into_owned()));
                    }
                }
                if ui.button(self.t("Reload", "Перечитать")).clicked() {
                    actions.push(Action::Refresh);
                }
            });
        });
        if self.log_text.is_empty() {
            ui.label(muted(self.t("No log yet: it appears after the game is started with BepInEx.", "Журнала пока нет: он появится после запуска игры с BepInEx.")));
            return;
        }
        let lines: Vec<&str> = self.log_text.lines().collect();
        let start = lines.len().saturating_sub(600);
        egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            for line in &lines[start..] {
                let color = if line.contains("[Error") || line.contains("[Fatal") {
                    RED
                } else if line.contains("[Warning") {
                    AMBER
                } else {
                    MUTED
                };
                ui.label(RichText::new(*line).monospace().size(12.5).color(color));
            }
        });
    }

    fn tab_settings(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading(self.t("Game folder", "Папка игры"));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(install) = &self.install {
                        if ui.button(self.t("Open", "Открыть")).clicked() {
                            actions.push(Action::Open(install.exe_dir.to_string_lossy().into_owned()));
                        }
                    }
                    if ui.button(self.t("Apply", "Применить")).clicked() {
                        actions.push(Action::SetGamePath(self.path_edit.clone()));
                    }
                    ui.add(egui::TextEdit::singleline(&mut self.path_edit).desired_width(ui.available_width()));
                });
            });
            ui.label(muted(self.t(
                "Found automatically through Steam. A path set by hand is remembered in dow4mm.json next to the manager.",
                "Находится автоматически через Steam. Путь, заданный вручную, запоминается в dow4mm.json рядом с менеджером.",
            )));

            ui.add_space(12.0);
            ui.heading(self.t("Nexus Mods API key", "API-ключ Nexus Mods"));
            if self.state.nexus_api_key.is_some() {
                ui.horizontal(|ui| {
                    let who = match &self.nexus_user {
                        Some(u) => format!("{}: {} ({})", self.t("Signed in as", "Вход выполнен"), u.name, if u.is_premium { "Premium" } else { self.t("free", "бесплатный") }),
                        None => self.t("A key is saved.", "Ключ сохранён.").to_string(),
                    };
                    ui.label(RichText::new(who).color(GREEN));
                    if ui.button(self.t("Forget the key", "Забыть ключ")).clicked() {
                        actions.push(Action::ForgetNexusKey);
                    }
                });
            }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(self.t("Where to get it", "Где взять")).clicked() {
                        actions.push(Action::Open("https://www.nexusmods.com/settings/api-keys".into()));
                    }
                    if ui.add_enabled(!self.key_edit.trim().is_empty() && self.busy.is_none(), egui::Button::new(self.t("Save and check", "Сохранить и проверить"))).clicked() {
                        actions.push(Action::SaveNexusKey);
                    }
                    let hint = self.lang.t("paste your personal key", "вставьте личный ключ");
                    ui.add(egui::TextEdit::singleline(&mut self.key_edit).password(true).desired_width(ui.available_width()).hint_text(RichText::new(hint).color(HINT)));
                });
            });
            ui.label(muted(self.t(
                "The key is stored as plain text in the game folder (_dow4mm/state.json): a portable tool has no protected storage. Do not share that file.",
                "Ключ хранится открытым текстом в папке игры (_dow4mm/state.json): у портативной программы нет защищённого хранилища. Не передавайте этот файл другим.",
            )));

            ui.add_space(12.0);
            ui.heading(self.t("Portable by design", "Портативность"));
            ui.label(self.t(
                "The manager is one file. It writes nothing to the registry or to your user profile. Its data (the list of mods, switched-off mods, profiles) lives in the _dow4mm folder inside the game. To get rid of the manager, delete its exe.",
                "Менеджер — это один файл. Он ничего не пишет в реестр и в профиль пользователя. Его данные (список модов, выключенные моды, профили) лежат в папке _dow4mm внутри игры. Чтобы избавиться от менеджера, удалите его exe.",
            ));
            if let Some(install) = &self.install {
                if install.manager_dir().is_dir() && ui.button(self.t("Open the _dow4mm folder", "Открыть папку _dow4mm")).clicked() {
                    actions.push(Action::Open(install.manager_dir().to_string_lossy().into_owned()));
                }
            }

            ui.add_space(12.0);
            ui.heading(self.t("Start over", "Начать с чистого листа"));
            ui.label(muted(self.t(
                "Deletes every mod, BepInEx, their settings and the manager's data from the game folder. The game itself is not touched.",
                "Удаляет из папки игры все моды, BepInEx, их настройки и данные менеджера. Сама игра не затрагивается.",
            )));
            ui.add_enabled_ui(!self.game_running && self.install.is_some(), |ui| {
                let (label, sure) = (self.t("Return the game to stock", "Вернуть игру к чистому виду"), self.t("Delete all mods and BepInEx?", "Удалить все моды и BepInEx?"));
                if confirm_button(ui, &mut self.confirm, "purge", label, sure) {
                    actions.push(Action::PurgeAll);
                }
            });
            ui.add_space(12.0);
            ui.label(muted(format!("dow4mm {}", env!("CARGO_PKG_VERSION"))));
        });
    }

    fn draw_no_game(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(self.t("Dawn of War IV was not found", "Dawn of War IV не найдена")).size(22.0).strong());
            ui.label(muted(self.t(
                "Paste the game folder: in Steam, right-click the game → Manage → Browse local files.",
                "Вставьте путь к папке игры: в Steam правый клик по игре → Управление → Просмотреть локальные файлы.",
            )));
            ui.add_space(10.0);
            ui.add(egui::TextEdit::singleline(&mut self.path_edit).desired_width(560.0).hint_text("D:\\SteamLibrary\\steamapps\\common\\DawnOfWar4"));
            if ui.add(accent_button(self.t("Use this folder", "Использовать эту папку"), BLUE)).clicked() {
                actions.push(Action::SetGamePath(self.path_edit.clone()));
            }
        });
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        // The catalog or another job may still be on its way.
        if self.busy.is_none() {
            self.frames += 1;
        }
        if self.frames == 12 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let image = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            if let Err(e) = save_png(&path, &image) {
                eprintln!("screenshot: {e}");
            }
            self.screenshot = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}

fn progress_text(label: &str, done: u64, total: Option<u64>) -> String {
    let mb = |b: u64| b as f64 / 1_048_576.0;
    match total {
        Some(t) if t > 0 => format!("{label} {:.1} / {:.1} MB", mb(done), mb(t)),
        _ => format!("{label} {:.1} MB", mb(done)),
    }
}

fn save_png(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), image.size[0] as u32, image.size[1] as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(image.as_raw()).map_err(|e| e.to_string())
}

impl eframe::App for ManagerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pump_messages();
        if self.last_poll.elapsed() > Duration::from_secs(2) {
            self.last_poll = Instant::now();
            if let Some(install) = &self.install {
                self.game_running = install.is_game_running();
                self.loader_state = loader::state(install);
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));

        let mut actions: Vec<Action> = Vec::new();
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        actions.extend(dropped.into_iter().map(Action::InstallZip));

        self.draw_header(ctx, &mut actions);
        if self.install.is_some() {
            self.draw_status(ctx, &mut actions);
            self.draw_nav(ctx);
        }
        self.draw_footer(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::symmetric(18, 14)))
            .show(ctx, |ui| {
                if self.install.is_none() {
                    return self.draw_no_game(ui, &mut actions);
                }
                match self.tab {
                    Tab::Mods => self.tab_mods(ui, &mut actions),
                    Tab::Browse => self.tab_browse(ui, &mut actions),
                    Tab::Profiles => self.tab_profiles(ui, &mut actions),
                    Tab::Loader => self.tab_loader(ui, &mut actions),
                    Tab::Log => self.tab_log(ui, &mut actions),
                    Tab::Settings => self.tab_settings(ui, &mut actions),
                }
            });

        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let rect = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("drop-overlay")));
            painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(190));
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                self.t("Drop the archive to install", "Отпустите архив, чтобы установить"),
                egui::FontId::proportional(26.0),
                Color32::WHITE,
            );
        }

        for action in actions {
            self.apply(ctx, action);
        }
        self.handle_screenshot(ctx);
    }
}
