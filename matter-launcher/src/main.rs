//! Matter's launcher: one window over a living background of characters.
#![cfg_attr(not(test), windows_subsystem = "windows")]
macro_rules! localized {
    ($en:literal, $ru:literal $(, $arg:expr)*) => {
        if crate::locale::russian() { format!($ru $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}
mod backdrop;
mod locale;
use locale::tr;
mod game;
mod bundle;
mod download;
mod sign;

use backdrop::{Backdrop, Look, Pane};
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, ViewportCommand, pos2, vec2};
use game::{Game, World};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const SCENES: [(&str, Color32); 3] = [
    ("Вода", Color32::from_rgb(92, 200, 224)),
    ("Лава", Color32::from_rgb(255, 138, 48)),
    ("Слизь", Color32::from_rgb(104, 220, 96)),
];
const INK: Color32 = Color32::from_rgb(240, 244, 248);
const SOFT: Color32 = Color32::from_rgb(196, 205, 216);
const OPTIONS: &str = "options.txt";
const EXTRAS: &str = "horizon-extras.txt";
const GRAPHICS: &str = "horizon-graphics.txt";
const OWN: &str = "matter-launcher.txt";

/// A row of the settings page: its name, what it does, its file and line, its choices.
struct Choice(&'static str, &'static str, &'static str, &'static str, &'static [(&'static str, &'static str)]);
const PACK: &str = "ComplementaryReimagined_r5.10.1.zip";
const YES: &[(&str, &str)] = &[("false", "Выкл"), ("true", "Вкл")];
const LOUD: &[(&str, &str)] = &[("0.0", "Тихо"), ("0.25", "25%"), ("0.5", "50%"), ("1.0", "100%")];
const SECTIONS: [(&str, &[Choice]); 4] = [
    ("Картинка", &[
        Choice("Шейдеры", "Тени, свет и небо от Complementary. Сильно снижают FPS", GRAPHICS, "pickedShaderPack", &[("", "Без них"), (PACK, "Красивые")]),
        Choice("Частицы жидкостей", "Больше частиц — пышнее вода и ниже FPS", EXTRAS, "matterParticles",
            &[("60000", "60 тыс"), ("120000", "120 тыс"), ("240000", "240 тыс"), ("400000", "Ультра")]),
        Choice("Сглаживание", "Убирает лесенки на краях блоков", GRAPHICS, "fxaa", YES),
        Choice("Облака", "Плоские быстрее объёмных", OPTIONS, "renderClouds", &[("\"false\"", "Нет"), ("\"fast\"", "Плоские"), ("\"true\"", "Объёмные")]),
        Choice("Яркость", "Насколько видно в темноте", OPTIONS, "gamma", &[("0.0", "Темно"), ("0.5", "Обычно"), ("1.0", "Ярко")]),
        Choice("Трава на боках", "Зелёные бока у блоков травы", EXTRAS, "betterGrass", &[("auto", "Авто"), ("off", "Обычная"), ("fast", "Простая"), ("fancy", "Красивая")]),
        Choice("Динамический свет", "Факел светит прямо из руки", EXTRAS, "dynamicLights", YES),
        Choice("Тени под мобами", "Круглые тени под мобами и игроками", OPTIONS, "entityShadows", YES),
    ]),
    ("Скорость", &[
        Choice("Дальность прорисовки", "В чанках. Сильнее всего влияет на память", OPTIONS, "renderDistance",
            &[("8", "8"), ("12", "12"), ("16", "16"), ("24", "24"), ("32", "32")]),
        Choice("Дальность симуляции", "Докуда живут мобы и растёт урожай", OPTIONS, "simulationDistance", &[("5", "5"), ("8", "8"), ("12", "12"), ("16", "16")]),
        Choice("Предел FPS", "Без предела видеокарта работает в полную силу", OPTIONS, "maxFps",
            &[("60", "60"), ("120", "120"), ("144", "144"), ("260", "Без лимита")]),
        Choice("Вертикальная синхронизация", "Без разрывов кадра, но не больше частоты экрана", OPTIONS, "enableVsync", YES),
        Choice("Чёткость картинки", "Ниже — быстрее, но мутнее", GRAPHICS, "resolutionScale", &[("50", "50%"), ("75", "75%"), ("100", "100%")]),
        Choice("Частицы игры", "Дым, взрывы, крошка от блоков", OPTIONS, "particles", &[("2", "Мало"), ("1", "Меньше"), ("0", "Все")]),
        Choice("Не рисовать скрытых мобов", "Те, что за стеной, не тратят FPS", GRAPHICS, "entityCulling", &[("off", "Выкл"), ("async", "Вкл")]),
        Choice("Дальние чанки попроще", "Видно дальше почти бесплатно", GRAPHICS, "lodDistance", &[("0", "Нет"), ("64", "64"), ("128", "128")]),
    ]),
    ("Игра", &[
        Choice("Язык лаунчера", "Меню Matter", OWN, "language", &[("en", "English"), ("ru", "Русский")]),
        Choice("Язык", "Язык меню и предметов", OPTIONS, "lang", &[("ru_ru", "Русский"), ("en_us", "English")]),
        Choice("Угол обзора", "Чем больше, тем шире видно", OPTIONS, "fov", &[("-0.25", "60"), ("0.0", "70"), ("0.5", "90"), ("1.0", "110")]),
        Choice("Скорость мыши", "Насколько быстро крутится камера", OPTIONS, "mouseSensitivity", &[("0.25", "50%"), ("0.5", "100%"), ("0.75", "150%"), ("1.0", "200%")]),
        Choice("Качание камеры", "Покачивание при ходьбе", OPTIONS, "bobView", YES),
        Choice("Автопрыжок", "Сам запрыгивает на блок", OPTIONS, "autoJump", YES),
        Choice("Приближение на Z", "Как подзорная труба, без предмета", EXTRAS, "zoom", YES),
        Choice("Миникарта", "Карта в углу экрана", EXTRAS, "minimap", YES),
    ]),
    ("Экран и звук", &[
        Choice("Полный экран", "Игра на весь монитор", OPTIONS, "fullscreen", YES),
        Choice("Размер интерфейса", "Кнопки, инвентарь и полоска здоровья", OPTIONS, "guiScale", &[("0", "Авто"), ("2", "Мелкий"), ("3", "Средний"), ("4", "Крупный")]),
        Choice("Счётчик FPS", "Цифра в углу", EXTRAS, "fps", YES),
        Choice("Координаты", "Где ты стоишь, без F3", EXTRAS, "hudCoords", YES),
        Choice("Нажатые клавиши", "WASD и мышь на экране", EXTRAS, "hudKeys", YES),
        Choice("Общая громкость", "Все звуки разом", OPTIONS, "soundCategory_master", LOUD),
        Choice("Музыка", "Только музыка игры", OPTIONS, "soundCategory_music", LOUD),
    ]),
];
/// What one press on the first page sets.
struct Mode(&'static str, &'static str, &'static [(&'static str, &'static str, &'static str)]);
const MODES: [Mode; 3] = [
    Mode("Макс FPS", "Всё лишнее выключено", &[(GRAPHICS, "pickedShaderPack", ""), (EXTRAS, "matterParticles", "60000"), (OPTIONS, "renderDistance", "8"),
        (OPTIONS, "simulationDistance", "5"), (OPTIONS, "renderClouds", "\"false\""), (OPTIONS, "particles", "2"), (OPTIONS, "maxFps", "260"),
        (OPTIONS, "enableVsync", "false"), (GRAPHICS, "entityCulling", "async"), (GRAPHICS, "fxaa", "false"), (OPTIONS, "entityShadows", "false")]),
    Mode("Баланс", "Красивая вода и много FPS", &[(GRAPHICS, "pickedShaderPack", ""), (EXTRAS, "matterParticles", "240000"), (OPTIONS, "renderDistance", "12"),
        (OPTIONS, "simulationDistance", "8"), (OPTIONS, "renderClouds", "\"fast\""), (OPTIONS, "particles", "0"), (OPTIONS, "maxFps", "260"),
        (OPTIONS, "enableVsync", "false"), (GRAPHICS, "entityCulling", "async"), (GRAPHICS, "fxaa", "false"), (OPTIONS, "entityShadows", "true")]),
    Mode("Красота", "Шейдеры и ультра частицы", &[(GRAPHICS, "pickedShaderPack", PACK), (EXTRAS, "matterParticles", "400000"), (OPTIONS, "renderDistance", "16"),
        (OPTIONS, "simulationDistance", "8"), (OPTIONS, "renderClouds", "\"true\""), (OPTIONS, "particles", "0"), (OPTIONS, "maxFps", "260"),
        (OPTIONS, "enableVsync", "false"), (GRAPHICS, "entityCulling", "async"), (GRAPHICS, "fxaa", "true"), (OPTIONS, "entityShadows", "true")]),
];
/// The game writes `1.0` where a hand may write `1`.
fn same(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 1e-4)
}

#[derive(Clone, Copy, PartialEq)]
enum Page { Home, Worlds, Settings }

#[derive(Clone, Copy)]
enum Icon { Play, Stop, Folder, Globe, Close, Least, Most, Plus }

struct App {
    transfer: Option<mpsc::Receiver<download::Event>>,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    auth_code: Option<String>,
    asset_progress: Option<f32>,
    installing: bool,
    game: Game,
    setup: Option<std::thread::JoinHandle<Result<(), String>>>,
    backdrop: Option<Arc<Backdrop>>,
    born: Instant,
    page: Page,
    scene: (usize, usize),
    changed: Instant,
    worlds: Vec<World>,
    world: Option<String>,
    log: Vec<String>,
    /// Of each row of the open section.
    values: Vec<Option<String>>,
    section: usize,
    mode: Option<usize>,
    /// The log shown in full.
    tall: bool,
    read: Option<Instant>,
    pictures: Vec<egui::TextureHandle>,
    /// The game's own title, from the player's copy; never part of the launcher.
    logo: Option<egui::TextureHandle>,
    coming: Option<mpsc::Receiver<egui::ColorImage>>,
    /// `--shot FILE`: draw the window once, save it and close.
    shot: Option<std::path::PathBuf>,
    frames: u32,
    /// `--press X,Y` with `--shot`: a real press there before the picture is taken.
    press: Option<Pos2>,
}

fn font(size: f32) -> FontId { FontId::new(size, FontFamily::Proportional) }
fn bold(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
/// `c` laid over what is behind as the eye expects; egui's own conversion goes through linear
/// light and turns thin plates grey.
fn tint(c: Color32, alpha: u8) -> Color32 {
    let part = |v: u8| (u16::from(v) * u16::from(alpha) / 255) as u8;
    Color32::from_rgba_premultiplied(part(c.r()), part(c.g()), part(c.b()), alpha)
}
fn glass(alpha: u8) -> Color32 { tint(Color32::from_rgb(16, 22, 32), alpha) }
fn white(alpha: u8) -> Color32 { tint(Color32::WHITE, alpha) }
fn between(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

fn draw_icon(ui: &Ui, icon: Icon, c: Pos2, color: Color32) {
    let p = ui.painter();
    let line = Stroke::new(1.6_f32, color);
    let path = |points: &[(f32, f32)]| p.add(egui::Shape::line(points.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), line));
    match icon {
        Icon::Play => { p.add(egui::Shape::convex_polygon(vec![c + vec2(-5., -7.), c + vec2(7., 0.), c + vec2(-5., 7.)], color, Stroke::NONE)); }
        Icon::Stop => { p.rect_filled(Rect::from_center_size(c, Vec2::splat(12.)), 3, color); }
        Icon::Folder => { path(&[(-8., 6.), (-8., -6.), (-2.5, -6.), (-0.5, -3.5), (8., -3.5), (8., 6.), (-8., 6.)]); }
        Icon::Globe => {
            p.circle_stroke(c, 7.5, line);
            path(&[(-7.5, 0.), (7.5, 0.)]);
            p.add(egui::Shape::ellipse_stroke(c, vec2(3.2, 7.5), line));
        }
        Icon::Close => { path(&[(-5., -5.), (5., 5.)]); path(&[(5., -5.), (-5., 5.)]); }
        Icon::Least => { path(&[(-5., 0.), (5., 0.)]); }
        Icon::Most => { p.rect_stroke(Rect::from_center_size(c, Vec2::splat(10.)), 2, line, StrokeKind::Middle); }
        Icon::Plus => { path(&[(-6., 0.), (6., 0.)]); path(&[(0., -6.), (0., 6.)]); }
    }
}

thread_local! {
    /// The glass of the frame being laid out; the background draws it all at once at the end.
    static PANES: std::cell::RefCell<Vec<Pane>> = const { std::cell::RefCell::new(Vec::new()) };
}
/// A pane of glass tinted with `fill`, as strongly as `fill` covers.
fn pane(rect: Rect, round: u8, fill: Color32, lift: f32) {
    let much = f32::from(fill.a()) / 255.0;
    if much <= 0.004 { return }
    let part = |v: u8| f32::from(v) / 255.0 / much;
    let tint = [part(fill.r()), part(fill.g()), part(fill.b())];
    PANES.with_borrow_mut(|p| p.push(Pane { rect, round: f32::from(round), tint, much, lift }));
}
/// A plate that can be pressed; its fill follows the pointer.
fn plate(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, rect: Rect, round: u8, fill: Color32, over: Color32) -> bool {
    let r = ui.interact(rect, Id::new(id), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(r.id, r.hovered(), 0.14);
    pane(rect, round, between(fill, over, t), t);
    r.clicked()
}
/// Text cut to `width`, so a long name never runs out of its plate.
fn label(ui: &Ui, at: Pos2, align: Align2, text: &str, font: FontId, color: Color32, width: f32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0));
    let galley = ui.fonts(|f| f.layout_job(job));
    let rect = align.anchor_size(at, galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}
fn ago(d: Duration) -> String {
    match d.as_secs() {
        s if s < 90 => crate::locale::pick("Just now", "только что").into(),
        s if s < 5400 => localized!("{} min ago", "{} мин назад", (s + 30) / 60),
        s if s < 129_600 => localized!("{} h ago", "{} ч назад", (s + 1800) / 3600),
        s => localized!("{} d ago", "{} дн назад", (s + 43_200) / 86_400),
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, args: &[String]) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        for (name, bytes) in [
            ("geist", &include_bytes!("../../horizon/crates/horizon-theme/fonts/Geist-Regular.ttf")[..]),
            ("geist-bold", &include_bytes!("../../horizon/crates/horizon-theme/fonts/Geist-SemiBold.ttf")[..]),
        ] {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(bytes)));
        }
        let plain = fonts.families.get_mut(&FontFamily::Proportional).expect("egui has this family");
        plain.insert(0, "geist".into());
        let mut heavy = plain.clone();
        heavy.insert(0, "geist-bold".into());
        fonts.families.insert(FontFamily::Name("bold".into()), heavy);
        cc.egui_ctx.set_fonts(fonts);
        let mut game = Game::find();
        locale::select(game.setting(OWN,"language").as_deref() == Some("ru"));
        let root = game.lab.clone();
        let repaint = cc.egui_ctx.clone();
        let setup = Some(std::thread::spawn(move || {
            let result = bundle::prepare(&root);
            repaint.request_repaint();
            result
        }));
        game.preparing = true;
        let backdrop = match cc.gl.as_ref().map(|gl| Backdrop::new(gl)) {
            Some(Ok(b)) => Some(Arc::new(b)),
            Some(Err(e)) => { game.trouble = Some(localized!("Background unavailable: {e}", "Фон не рисуется: {e}")); None }
            None => None,
        };
        let logo = image::open(game.title()).ok().map(|i| {
            // The lower part of the picture is empty.
            let i = i.crop_imm(0, 0, i.width(), i.height() * 44 / 64).to_rgba8();
            let size = [i.width() as usize, i.height() as usize];
            cc.egui_ctx.load_texture("title", egui::ColorImage::from_rgba_unmultiplied(size, i.as_raw()), Default::default())
        });
        let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
        let scene = value("--scene").cloned().or_else(|| game.setting(OWN, "scene")).and_then(|s| s.parse().ok()).filter(|s| *s < SCENES.len()).unwrap_or(0);
        let page = match value("--page").map(String::as_str) { Some("worlds") => Page::Worlds, Some("settings") => Page::Settings, _ => Page::Home };
        let (send, coming) = mpsc::channel();
        let (files, ctx) = (game.pictures(4), cc.egui_ctx.clone());
        std::thread::spawn(move || {
            for file in files {
                let Ok(picture) = image::open(file) else { continue };
                let small = picture.thumbnail(480, 270).to_rgba8();
                let size = [small.width() as usize, small.height() as usize];
                if send.send(egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw())).is_err() { return }
                ctx.request_repaint();
            }
        });
        let now = Instant::now();
        Self {
            transfer: None, cancel: Arc::default(), auth_code: None, asset_progress: None, installing: false,
            game, setup, backdrop, born: now, page, scene: (scene, scene), changed: now, worlds: Vec::new(), world: None, log: Vec::new(),
            values: Vec::new(), section: value("--section").and_then(|s| s.parse().ok()).filter(|s| *s < SECTIONS.len()).unwrap_or(0), mode: None, tall: false, read: None, pictures: Vec::new(), logo, coming: Some(coming), shot: value("--shot").map(Into::into), frames: 0,
            press: value("--press").and_then(|p| { let (x, y) = p.split_once(',')?; Some(pos2(x.parse().ok()?, y.parse().ok()?)) }),
        }
    }
    fn accent(&self) -> Color32 { SCENES[self.scene.1].1 }

    /// Reads the files the window shows, twice a second at most.
    fn download_files(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        self.cancel = Arc::default();
        let job = download::Job { tx, stop: self.cancel.clone() };
        let root = self.game.lab.clone();
        let repaint = ctx.clone();
        self.transfer = Some(rx);
        self.installing = false;
        self.asset_progress = None;
        self.game.trouble = None;
        self.game.preparing = true;
        self.log.clear();
        self.tall = true;
        self.setup = Some(std::thread::spawn(move || {
            let result = job.download(&root);
            repaint.request_repaint();
            result
        }));
    }

    fn refresh(&mut self) {
        if self.read.is_some_and(|t| t.elapsed() < Duration::from_millis(500)) { return }
        self.read = Some(Instant::now());
        self.worlds = self.game.worlds();
        if self.world.as_ref().is_some_and(|w| !self.worlds.iter().any(|x| x.folder == *w)) { self.world = None }
        if self.transfer.is_none() {
            self.log = self.game.log().into_iter().map(|l| l.replace("Horizon", "Matter")).collect();
        }
        self.values = SECTIONS[self.section].1.iter().map(|c| self.game.setting(c.2, c.3)).collect();
        let on = |m: &Mode| m.2.iter().all(|(file, key, value)| self.game.setting(file, key).is_some_and(|v| same(&v, value)));
        self.mode = MODES.iter().position(on);
    }

    /// The window has no frame of its own: its top moves it. Asked before anything else there, so
    /// the tabs and buttons drawn later take their own presses.
    fn handle(&mut self, ui: &mut Ui, all: Rect) {
        let ctx = ui.ctx().clone();
        let top = Rect::from_min_size(all.min, vec2(all.width(), 64.0));
        let r = ui.interact(top, Id::new("move"), Sense::click_and_drag());
        if r.drag_started() { ctx.send_viewport_cmd(ViewportCommand::StartDrag) }
        let large = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if r.double_clicked() { ctx.send_viewport_cmd(ViewportCommand::Maximized(!large)) }
    }

    /// Its buttons, and its edges, which size it.
    fn bar(&mut self, ui: &mut Ui, all: Rect) {
        let ctx = ui.ctx().clone();
        let large = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut x = all.max.x - 30.0;
        for (id, icon, act) in [
            ("close", Icon::Close, ViewportCommand::Close),
            ("most", Icon::Most, ViewportCommand::Maximized(!large)),
            ("least", Icon::Least, ViewportCommand::Minimized(true)),
        ] {
            let at = Rect::from_center_size(pos2(x, 36.0), vec2(38.0, 34.0));
            let r = ui.interact(at, Id::new(id), Sense::click());
            if r.clicked() { ctx.send_viewport_cmd(act) }
            draw_icon(ui, icon, at.center(), INK);
            x -= 42.0;
        }
        if large { return }
        use egui::viewport::ResizeDirection as D;
        let e = 6.0;
        for (name, rect, way, cursor) in [
            ("e", Rect::from_min_max(pos2(all.max.x - e, all.min.y), all.max), D::East, egui::CursorIcon::ResizeHorizontal),
            ("s", Rect::from_min_max(pos2(all.min.x, all.max.y - e), all.max), D::South, egui::CursorIcon::ResizeVertical),
            ("se", Rect::from_min_max(all.max - Vec2::splat(e * 3.0), all.max), D::SouthEast, egui::CursorIcon::ResizeNwSe),
        ] {
            if ui.interact(rect, Id::new(("size", name)), Sense::drag()).on_hover_cursor(cursor).drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::BeginResize(way));
            }
        }
    }

    fn side(&mut self, ui: &mut Ui, rect: Rect, running: bool) {
        pane(rect, 28, glass(122), 0.0);
        let (x, w) = (rect.min.x + 12.0, rect.width() - 24.0);
        label(ui, pos2(x + 8.0, rect.min.y + 26.0), Align2::LEFT_CENTER, crate::locale::pick("Worlds", "Миры"), font(14.0), SOFT, w);
        let mut y = rect.min.y + 46.0;
        let last = rect.max.y - 178.0;
        let now = std::time::SystemTime::now();
        let mut rows: Vec<(Option<String>, String, String)> = vec![(None, crate::locale::pick("Game menu", "Меню игры").into(), crate::locale::pick("Choose a world in game", "Выбрать мир внутри").into())];
        rows.extend(self.worlds.iter().map(|w| (Some(w.folder.clone()), w.folder.clone(), ago(now.duration_since(w.played).unwrap_or_default()))));
        for (folder, name, about) in rows {
            if y + 54.0 > last { break }
            let chosen = self.world == folder;
            let at = Rect::from_min_size(pos2(x, y), vec2(w, 52.0));
            if plate(ui, ("world", &folder), at, 17, if chosen { tint(self.accent(), 43) } else { white(0) }, tint(self.accent(), 57)) { self.world = folder.clone() }
            let badge = Rect::from_min_size(at.min + vec2(8.0, 9.0), Vec2::splat(34.0));
            ui.painter().rect_filled(badge, 9, if chosen { tint(self.accent(), 70) } else { white(16) });
            draw_icon(ui, if folder.is_some() { Icon::Globe } else { Icon::Plus }, badge.center(), if chosen { self.accent() } else { SOFT });
            label(ui, at.min + vec2(52.0, 17.0), Align2::LEFT_CENTER, &name, bold(14.5), INK, w - 62.0);
            label(ui, at.min + vec2(52.0, 35.0), Align2::LEFT_CENTER, if chosen && running { crate::locale::pick("Running", "Запущено") } else { &about }, font(12.5), SOFT, w - 62.0);
            y += 57.0;
        }
        // The background's three scenes, which colour the window too.
        let mut y = rect.max.y - 152.0;
        label(ui, pos2(x + 8.0, y), Align2::LEFT_CENTER, crate::locale::pick("Background", "Фон"), font(14.0), SOFT, w);
        y += 18.0;
        for (n, (name, color)) in SCENES.iter().enumerate() {
            let at = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
            let on = self.scene.1 == n;
            if plate(ui, ("scene", n), at, 60, if on { tint(*color, 46) } else { white(0) }, tint(*color, 55)) && !on {
                self.scene = (self.scene.1, n);
                self.changed = Instant::now();
                self.game.set(OWN, "scene", &n.to_string());
            }
            ui.painter().circle_filled(at.min + vec2(18.0, 17.0), if on { 5.5 } else { 4.0 }, *color);
            label(ui, at.min + vec2(34.0, 17.0), Align2::LEFT_CENTER, tr(name), font(14.5), if on { INK } else { SOFT }, w - 40.0);
            if on {
                let c = at.right_center() - vec2(19.0, 0.0);
                ui.painter().add(egui::Shape::line(vec![c+vec2(-4.0,0.0),c+vec2(-1.0,3.0),c+vec2(5.0,-3.0)], Stroke::new(1.7_f32,*color)));
            }
            y += 38.0;
        }
    }

    fn console(&mut self, ui: &mut Ui, rect: Rect) {
        pane(rect, 24, glass(145), 0.0);
        let c = rect.min + vec2(26.0, 22.0);
        let stroke = Stroke::new(1.7_f32, self.accent());
        ui.painter().add(egui::Shape::line(vec![c+vec2(-5.0,-4.0),c+vec2(-1.0,0.0),c+vec2(-5.0,4.0)], stroke));
        ui.painter().line_segment([c+vec2(1.0,4.0),c+vec2(7.0,4.0)],stroke);
        label(ui, rect.min + vec2(45.0, 22.0), Align2::LEFT_CENTER, crate::locale::pick("Console", "Консоль"), bold(14.5), INK, 200.0);
        let more = Rect::from_min_size(pos2(rect.max.x - 108.0, rect.min.y + 8.0), vec2(96.0, 28.0));
        if plate(ui, "more", more, 60, white(26), white(60)) { self.tall = !self.tall }
        ui.painter().text(more.center(), Align2::CENTER_CENTER, if self.tall { crate::locale::pick("Collapse", "Свернуть") } else { crate::locale::pick("Expand", "Развернуть") }, font(12.5), INK);
        if let Some(code) = &self.auth_code {
            label(ui, rect.min + vec2(20.0, 54.0), Align2::LEFT_CENTER,
                locale::pick("Sign in via Horizon. Enter this code only on the Microsoft page.",
                             "Вход через Horizon. Вводи код только на странице Microsoft."),
                font(15.0), INK, rect.width()-40.0);
            let link = Rect::from_min_size(rect.min + vec2(18.0, 72.0), vec2(276.0, 40.0));
            if plate(ui, "verify", link, 20, white(30), white(58)) {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://microsoft.com/devicelogin"));
            }
            ui.painter().text(link.center(), Align2::CENTER_CENTER, "microsoft.com/devicelogin", bold(16.0), INK);
            ui.painter().text(link.right_center()+vec2(24.0,0.0), Align2::LEFT_CENTER, code, FontId::monospace(22.0), self.accent());
            return;
        }
        if let Some(progress) = self.asset_progress {
            let left = rect.left() + 141.0;
            let width = rect.width() - 328.0;
            let track = Rect::from_min_size(pos2(left, rect.top()+20.0), vec2(width, 5.0));
            ui.painter().rect_filled(track, 3, white(30));
            ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(width * progress, 5.0)), 3, self.accent());
            ui.painter().text(track.right_center()+vec2(12.0,0.0), Align2::LEFT_CENTER, format!("{}%", (100.0*progress) as u32), bold(13.0), INK);
        }
        let fit = ((rect.height() - 50.0) / 17.0).max(0.0) as usize;
        if self.log.is_empty() {
            label(ui, rect.min + vec2(20.0, 50.0), Align2::LEFT_CENTER, crate::locale::pick("Game logs will appear here", "Здесь будет журнал игры"), font(13.5), SOFT, rect.width() - 40.0);
        }
        for (n, line) in self.log.iter().skip(self.log.len().saturating_sub(fit)).enumerate() {
            let bad = line.contains("ERROR") || line.contains("panic");
            let color = if bad { Color32::from_rgb(255, 150, 130) } else { Color32::from_rgb(206, 215, 224) };
            label(ui, rect.min + vec2(20.0, 49.0 + n as f32 * 17.0), Align2::LEFT_CENTER, line, FontId::monospace(12.0), color, rect.width() - 40.0);
        }
    }

    fn home(&mut self, ui: &mut Ui, rect: Rect, running: bool) {
        let accent = self.accent();
        let wide = (rect.width() - 20.0).min(600.0);
        sign::title(ui, rect.min - vec2(0.0, 8.0), wide, self.logo.as_ref(), accent);
        let about = match (&self.game.trouble, self.game.missing(), self.game.since) {
            (Some(t), ..) => t.clone(),
            (_, Some(m), _) => m.to_owned(),
            (.., Some(t)) => localized!("Playing for {} min", "Вы играете уже {} мин. Приятной игры!", t.elapsed().as_secs() / 60),
            _ => crate::locale::pick("Shape flowing water, molten lava and springy slime in real time.", "Вода, лава и упругая слизь реагируют на каждый блок.").to_owned(),
        };
        let wrong = !self.game.preparing && (self.game.trouble.is_some() || self.game.missing().is_some());
        let caption = rect.min + vec2(17.0, 174.0);
        ui.painter().rect_filled(Rect::from_center_size(caption - vec2(13.0,0.0), vec2(3.0,18.0)), 2, accent);
        let line = label(ui, caption, Align2::LEFT_CENTER, &about, font(18.0), INK, rect.width() - 28.0);
        if wrong { ui.painter().circle_filled(line.right_center() + vec2(12.0, 0.0), 4.0, Color32::from_rgb(255, 120, 96)); }
        // Play, the build it starts, and the game's folder.
        let y = rect.min.y + 208.0;
        let downloading = self.game.preparing && self.transfer.is_some();
        let missing = !running && !self.game.preparing && self.game.missing().is_some();
        let play = Rect::from_min_size(pos2(rect.min.x, y), vec2(if missing { 292.0 } else { 214.0 }, 58.0));
        let stopping = downloading && self.cancel.load(std::sync::atomic::Ordering::Relaxed);
        let ready = !self.game.preparing || (downloading && !self.installing && !stopping);
        let fill = if !ready { glass(165) } else if running { glass(128) } else { accent };
        let over = if ready && !running { between(accent, Color32::WHITE, 0.25) } else { fill };
        let pressed = plate(ui, "play", play, 60, fill, over);
        let ink = if running || !ready { INK } else { Color32::from_rgb(6, 10, 14) };
        let action = if running { locale::pick("Running", "Игра идёт") }
            else if self.installing { locale::pick("Installing…", "Установка…") }
            else if stopping { locale::pick("Stopping…", "Отмена…") }
            else if downloading { locale::pick("Cancel", "Отменить") }
            else if missing { locale::pick("Download Minecraft", "Скачать Minecraft") }
            else if !ready { locale::pick("Preparing…", "Подготовка…") }
            else { locale::pick("Play", "Играть") };
        let text = ui.painter().layout_no_wrap(action.into(), bold(20.0), ink);
        let middle = play.center() + vec2(if missing || !ready { 0.0 } else { 12.0 },0.0);
        if ready && !missing {
            draw_icon(ui, if running || downloading { Icon::Stop } else { Icon::Play }, middle - vec2(text.size().x * 0.5 + 18.0,0.0), ink);
        }
        ui.painter().galley(middle - text.size()*0.5, text, ink);
        if pressed && ready && !running {
            if downloading {
                self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            } else if missing {
                self.download_files(ui.ctx());
            } else {
                self.transfer = None;
                self.log.clear();
                self.game.start(self.world.as_deref());
            }
        }
        let build = Rect::from_min_size(pos2(play.max.x + 12.0, y), vec2(214.0, 58.0));
        pane(build, 60, glass(128), 0.0);
        let status = build.right_center() - vec2(25.0,0.0);
        let indicator = if wrong { Color32::from_rgb(255,122,100) } else if ready { accent } else { SOFT };
        ui.painter().circle_filled(status,8.0,tint(indicator,38));
        ui.painter().circle_filled(status,3.5,indicator);
        label(ui, build.min + vec2(26.0, 19.0), Align2::LEFT_CENTER, crate::locale::pick("Game build", "Сборка игры"), font(12.5), SOFT, 180.0);
        let age = self.game.build_age().map_or(crate::locale::pick("None", "нет").into(), ago);
        label(ui, build.min + vec2(26.0, 39.0), Align2::LEFT_CENTER, &age, bold(15.5), INK, 180.0);
        let folder = Rect::from_min_size(pos2(build.max.x + 12.0, y), vec2(58.0, 58.0));
        if plate(ui, "folder", folder, 60, glass(128), glass(104)) { self.game.open(&self.game.home()) }
        draw_icon(ui, Icon::Folder, folder.center(), INK);

        let rest = Rect::from_min_max(pos2(rect.min.x, y + 74.0), rect.max);
        let high = if self.tall { rest.height() } else { 124.0_f32.min(rest.height()) };
        let lift = if self.tall { 0.0 } else { 86.0_f32.min(rest.height() - high) };
        self.console(ui, Rect::from_min_max(pos2(rest.min.x, rest.max.y - high - lift), rest.max - vec2(0.0, lift)));
        // The player's own pictures, where a large window has room for them.
        let (from, to) = (rest.min.y, rest.max.y - high - lift - 12.0);
        if self.tall || to - from < 134.0 { return }
        let mut x = rest.min.x;
        for t in &self.pictures {
            let size = t.size_vec2() * (134.0 / t.size_vec2().y);
            if x + size.x > rest.max.x + 1.0 { break }
            egui::Image::new(t).corner_radius(12).paint_at(ui, Rect::from_min_size(pos2(x, to - 134.0), size));
            x += size.x + 12.0;
        }
    }

    fn worlds(&mut self, ui: &mut Ui, rect: Rect, running: bool) {
        ui.painter().text(rect.min + vec2(20.0, 24.0), Align2::LEFT_CENTER, crate::locale::pick("Worlds", "Миры"), bold(30.0), INK);
        let button = Rect::from_min_size(pos2(rect.max.x - 190.0, rect.min.y + 4.0), vec2(190.0, 42.0));
        if plate(ui, "saves", button, 60, glass(128), glass(104)) { self.game.open(&self.game.home().join("saves")) }
        draw_icon(ui, Icon::Folder, button.left_center() + vec2(24.0, 0.0), INK);
        label(ui, button.left_center() + vec2(44.0, 0.0), Align2::LEFT_CENTER, crate::locale::pick("Worlds folder", "Папка миров"), font(15.0), INK, 140.0);
        if self.worlds.is_empty() {
            label(ui, rect.min + vec2(0.0, 84.0), Align2::LEFT_CENTER, crate::locale::pick("No worlds yet. Select Play to create your first world.", "Миров пока нет. Нажми «Играть» и создай первый."), font(16.0), INK, rect.width());
        }
        let now = std::time::SystemTime::now();
        let names: Vec<(String, String)> = self.worlds.iter().map(|w| (w.folder.clone(), ago(now.duration_since(w.played).unwrap_or_default()))).collect();
        let mut y = rect.min.y + 66.0;
        for (name, when) in names {
            if y + 66.0 > rect.max.y { break }
            let at = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), 62.0));
            pane(at, 24, glass(118), 0.0);
            label(ui, at.min + vec2(20.0, 22.0), Align2::LEFT_CENTER, &name, bold(17.0), INK, at.width() - 190.0);
            label(ui, at.min + vec2(20.0, 43.0), Align2::LEFT_CENTER, &localized!("Last played {when}", "Играли {when}"), font(13.0), SOFT, at.width() - 190.0);
            if !running && self.game.missing().is_none() {
                let go = Rect::from_min_size(pos2(at.max.x - 138.0, y + 11.0), vec2(126.0, 40.0));
                if plate(ui, ("go", &name), go, 60, self.accent(), INK) { self.transfer = None; self.log.clear(); self.world = Some(name.clone()); self.game.start(Some(&name)) }
                let ink = Color32::from_rgb(6, 10, 14);
                draw_icon(ui, Icon::Play, go.left_center() + vec2(24.0, 0.0), ink);
                label(ui, go.left_center() + vec2(42.0, 0.0), Align2::LEFT_CENTER, crate::locale::pick("Play", "Играть"), bold(15.0), ink, 80.0);
            }
            y += 70.0;
        }
    }

    fn settings(&mut self, ui: &mut Ui, rect: Rect, running: bool) {
        let head = Rect::from_min_size(rect.min - vec2(0.0, 12.0), vec2(rect.width(), 70.0));
        pane(head, 26, glass(128), 0.0);
        ui.painter().text(head.min + vec2(22.0, 25.0), Align2::LEFT_CENTER, crate::locale::pick("Settings", "Настройки"), bold(23.0), INK);
        let note = if running { crate::locale::pick("Close the game to edit", "Закрой игру, чтобы менять") } else { crate::locale::pick("Applied on launch", "Сработают при запуске") };
        label(ui, head.min + vec2(22.0, 50.0), Align2::LEFT_CENTER, note, font(13.0), SOFT, 240.0);
        let mut x = head.max.x - 14.0 - 136.0 * SECTIONS.len() as f32;
        for (n, (name, _)) in SECTIONS.iter().enumerate() {
            let at = Rect::from_min_size(pos2(x, head.min.y + 15.0), vec2(130.0, 40.0));
            let on = self.section == n;
            if plate(ui, ("section", n), at, 60, if on { tint(self.accent(), 70) } else { white(14) }, if on { tint(self.accent(), 76) } else { white(44) }) { self.section = n; self.read = None }
            ui.painter().text(at.center(), Align2::CENTER_CENTER, tr(name), if on { bold(14.0) } else { font(14.0) }, INK);
            x += 136.0;
        }
        // The section pressed just now has its values read next frame.
        if self.read.is_none() { return }
        let mut y = head.max.y + 10.0;
        let speed = self.section == 1;
        if speed {
            let rest = Rect::from_min_max(pos2(rect.min.x, y), rect.max);
            let each = (rest.width() - 24.0) / 3.0;
            let accent = self.accent();
            for (n, Mode(name, about, lines)) in MODES.iter().enumerate() {
                let at = Rect::from_min_size(rest.min + vec2((each + 12.0) * n as f32, 0.0), vec2(each, 74.0));
                let on = self.mode == Some(n);
                let fill = glass(118);
                if plate(ui, ("mode", n), at, 24, fill, if running { fill } else { between(fill, white(90), 0.35) }) && !running {
                    for (file, key, value) in *lines { self.game.set(file, key, value) }
                    self.read = None;
                }
                let mark = at.left_center() + vec2(26.0, 0.0);
                ui.painter().circle_stroke(mark, 8.0, Stroke::new(1.8_f32, if on { accent } else { SOFT }));
                if on { ui.painter().circle_filled(mark, 4.5, accent); }
                label(ui, at.min + vec2(48.0, 27.0), Align2::LEFT_CENTER, tr(name), bold(16.0), INK, each - 60.0);
                label(ui, at.min + vec2(48.0, 49.0), Align2::LEFT_CENTER, tr(about), font(13.0), SOFT, each - 60.0);
            }
            y += 82.0;
        }
        let step = ((rect.max.y - y) / SECTIONS[self.section].1.len() as f32).clamp(46.0, 62.0);
        for (n, Choice(name, about, file, key, choices)) in SECTIONS[self.section].1.iter().enumerate() {
            let at = Rect::from_min_size(pos2(rect.min.x, y), vec2(rect.width(), step - 4.0));
            pane(at, 20, glass(128), 0.0);
            let each = 98.0;
            let wide = each * choices.len() as f32;
            let room = at.width() - wide - 48.0;
            label(ui, at.min + vec2(20.0, step * 0.5 - 12.0), Align2::LEFT_CENTER, tr(name), bold(15.0), INK, room);
            label(ui, at.min + vec2(20.0, step * 0.5 + 6.0), Align2::LEFT_CENTER, tr(about), font(12.5), SOFT, room);
            // Nothing written yet means the game's own default, which for particles is the most.
            let now = self.values.get(n).cloned().flatten().or_else(|| match *key {
                "language" => Some("en".into()),
                "lang" => Some("en_us".into()),
                "matterParticles" => Some("400000".into()),
                _ => None,
            });
            for (i, (value, shown)) in choices.iter().enumerate() {
                let b = Rect::from_min_size(pos2(at.max.x - 10.0 - wide + each * i as f32, y + step * 0.5 - 20.0), vec2(each - 6.0, 36.0));
                let on = now.as_deref().is_some_and(|v| same(v, value));
                let fill = if on { tint(self.accent(), 232) } else { white(22) };
                if plate(ui, ("choice", self.section, n, i), b, 60, fill, if on || running { fill } else { white(60) }) && !on && !running {
                    self.game.set(file, key, value);
                    if *file == OWN && *key == "language" { locale::select(*value == "ru"); }
                    self.read = None;
                }
                ui.painter().text(b.center(), Align2::CENTER_CENTER, tr(shown), font(13.5), if on { Color32::from_rgb(6, 10, 14) } else { INK });
            }
            y += step;
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        let (Some(_), Some(pos)) = (&self.shot, self.press) else { return };
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        match self.frames {
            8 => input.events.push(egui::Event::PointerMoved(pos)),
            12 => input.events.push(button(true)),
            15 => input.events.push(button(false)),
            _ => {}
        }
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let finished = self.setup.as_ref().is_some_and(|t| t.is_finished());
        if let Some(rx) = &self.transfer {
            for event in rx.try_iter() {
                match event {
                    download::Event::Installing => { self.installing = true; self.asset_progress = None; }
                    download::Event::Assets(n, total) => {
                        self.asset_progress = Some(self.asset_progress.unwrap_or(0.0).max(n as f32 / total as f32));
                    }
                    download::Event::Prompt(code) => self.auth_code = code,
                    download::Event::Line(line) => self.log.push(line),
                }
            }
            if !finished && self.game.preparing { ctx.request_repaint_after(Duration::from_millis(150)); }
        }
        if finished {
            self.auth_code = None;
            self.installing = false;
            self.asset_progress = None;
            self.game.preparing = false;
            self.game.trouble = self.setup.take().unwrap().join().unwrap_or_else(|_| Err(crate::locale::pick("Could not prepare files", "Ошибка подготовки файлов").into())).err();
            if self.transfer.is_some() {
                if let Some(error) = &self.game.trouble { self.log.push(error.clone()); }
            }
            if self.logo.is_none() {
                if let Ok(i) = image::open(self.game.title()) {
                    let i = i.crop_imm(0, 0, i.width(), i.height() * 44 / 64).to_rgba8();
                    self.logo = Some(ctx.load_texture("title", egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()), Default::default()));
                }
            }
        }
        let running = self.game.running();
        self.refresh();
        if let Some(coming) = &self.coming {
            loop {
                match coming.try_recv() {
                    Ok(p) => { let n = self.pictures.len(); self.pictures.push(ctx.load_texture(format!("picture {n}"), p, Default::default())) }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => { self.coming = None; break }
                }
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(Color32::BLACK)).show(ctx, |ui| {
            let all = ui.max_rect();
            // Kept free for the background, which must lie lowest but knows its glass only at the end.
            let lowest = ui.painter().add(egui::Shape::Noop);
            PANES.with_borrow_mut(Vec::clear);
            self.handle(ui, all);
            self.side(ui, Rect::from_min_max(all.min + Vec2::splat(14.0), pos2(all.min.x + 256.0, all.max.y - 14.0)), running);
            let tabs = Rect::from_min_size(pos2(all.min.x + 278.0, all.min.y + 14.0), vec2(344.0, 46.0));
            pane(tabs, 60, glass(122), 0.0);
            let mut x = tabs.min.x + 5.0;
            for (page, name, w) in [(Page::Home, crate::locale::pick("Home", "Главная"), 104.0), (Page::Worlds, crate::locale::pick("Worlds", "Миры"), 92.0), (Page::Settings, crate::locale::pick("Settings", "Настройки"), 138.0)] {
                let at = Rect::from_min_size(pos2(x, tabs.min.y + 5.0), vec2(w - 2.0, 36.0));
                let on = self.page == page;
                if on {
                    // One drop that flows from tab to tab.
                    let left = ctx.animate_value_with_time(Id::new("tab drop x"), at.min.x, 0.22);
                    let wide = ctx.animate_value_with_time(Id::new("tab drop w"), at.width(), 0.22);
                    pane(Rect::from_min_size(pos2(left, at.min.y), vec2(wide, at.height())), 60, tint(self.accent(), 74), 0.0);
                }
                if plate(ui, ("tab", name), at, 60, white(0), if on { white(0) } else { white(26) }) { self.page = page }
                ui.painter().text(at.center(), Align2::CENTER_CENTER, tr(name), if on { bold(15.0) } else { font(15.0) }, if on { INK } else { SOFT });
                x += w;
            }
            let body = Rect::from_min_max(pos2(all.min.x + 284.0, all.min.y + 92.0), all.max - vec2(22.0, 16.0));
            if self.page == Page::Worlds {
                let head = Rect::from_min_size(body.min - vec2(0.0, 6.0), vec2(130.0, 60.0));
                pane(head, 24, glass(128), 0.0);
            }
            self.bar(ui, all);
            match self.page {
                Page::Home => self.home(ui, body, running),
                Page::Worlds => self.worlds(ui, body, running),
                Page::Settings => self.settings(ui, body, running),
            }
            if let Some(b) = &self.backdrop {
                let mix = (self.changed.elapsed().as_secs_f32() / 1.1).min(1.0);
                let look = Look { from: self.scene.0 as i32, to: self.scene.1 as i32, mix, time: self.born.elapsed().as_secs_f32() + 20.0 };
                let panes = PANES.with_borrow(Vec::clone);
                ui.painter().set(lowest, backdrop::shape(all, b.clone(), look, panes));
            }
        });
        // The game needs the GPU more: the background all but stops while one runs.
        let calm = running || !ctx.input(|i| i.focused);
        ctx.request_repaint_after(if running { Duration::from_millis(1000) } else if calm { Duration::from_millis(100) } else { Duration::from_millis(33) });

        if let Some(file) = self.shot.clone() {
            self.frames += 1;
            if self.frames >= 40 && !self.game.preparing && self.frames % 10 == 0 { ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default())) }
            let taken = ctx.input(|i| i.events.iter().find_map(|e| match e { egui::Event::Screenshot { image, .. } => Some(image.clone()), _ => None }));
            if let Some(i) = taken {
                let saved = image::save_buffer(&file, i.as_raw(), i.size[0] as u32, i.size[1] as u32, image::ColorType::Rgba8);
                self.shot = None;
                if let Err(e) = saved { let _ = std::fs::write(file.with_extension("txt"), e.to_string()); }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            ctx.request_repaint();
        }
    }
}

fn icon() -> egui::IconData {
    let i = image::load_from_memory(include_bytes!("../icon.png")).expect("the icon is a picture").thumbnail(256, 256).to_rgba8();
    egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let view = egui::ViewportBuilder::default()
        .with_title("Matter")
        .with_inner_size([1240.0, 780.0])
        .with_min_inner_size([1040.0, 710.0])
        .with_decorations(false)
        .with_icon(icon())
        .with_active(!args.iter().any(|a| a == "--shot"));
    let options = eframe::NativeOptions { viewport: view, centered: true, ..Default::default() };
    eframe::run_native("Matter", options, Box::new(move |cc| Ok(Box::new(App::new(cc, &args)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mode_only_sets_what_the_settings_page_shows() {
        for Mode(name, _, lines) in &MODES {
            for (file, key, value) in *lines {
                let row = SECTIONS.iter().flat_map(|s| s.1).find(|c| c.2 == *file && c.3 == *key);
                assert!(row.is_some_and(|c| c.4.iter().any(|(v, _)| same(v, value))), "{name}: {key} = {value}");
            }
        }
        assert!(same("1", "1.0") && !same("", "0") && !same("ru_ru", "en_us"));
    }
}
