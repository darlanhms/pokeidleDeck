//! Estado do deck, layout aplicado às webviews e a janela principal.

use crate::{
    accounts,
    config::{DeckConfig, LayoutMode, WindowBounds, MAX_ACCOUNTS},
    layout,
};
use serde::Serialize;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{mpsc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect, WebviewBuilder, WebviewUrl,
    Window, WindowBuilder, WindowEvent,
};
use uuid::Uuid;

pub const TOP_BAR: f64 = 46.0;
pub const BOTTOM_BAR: f64 = 30.0;
pub const HEADER: f64 = 34.0;
const GAP: f64 = 4.0;
const DEFAULT_SIZE: (f64, f64) = (1400.0, 900.0);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    #[default]
    Starting,
    Loading,
    Ok,
    Off,
}

#[derive(Clone, Debug, Default)]
pub struct Runtime {
    pub status: Status,
    /// Quando a página do jogo terminou de carregar (ms desde a época), para o "rodando há".
    pub started_at: Option<u64>,
}

pub struct Deck {
    config: Mutex<DeckConfig>,
    path: PathBuf,
    reports: Mutex<HashMap<Uuid, serde_json::Value>>,
    runtime: Mutex<HashMap<Uuid, Runtime>>,
    inset: Mutex<f64>,
    applied_zoom: Mutex<HashMap<Uuid, f64>>,
    window: Mutex<Option<WindowBounds>>,
}

impl Deck {
    /// Muda a config e grava o deck.json.
    pub fn update<T>(&self, change: impl FnOnce(&mut DeckConfig) -> T) -> T {
        let mut config = self.config.lock().unwrap();
        let result = change(&mut config);
        if let Err(err) = config.save(&self.path) {
            eprintln!("[deck] não salvou {}: {err}", self.path.display());
        }
        result
    }

    pub fn read<T>(&self, f: impl FnOnce(&DeckConfig) -> T) -> T {
        f(&self.config.lock().unwrap())
    }

    pub fn accounts(&self) -> Vec<crate::config::Account> {
        self.read(|c| c.accounts.clone())
    }

    pub fn last_report(&self, id: Uuid) -> Option<serde_json::Value> {
        self.reports.lock().unwrap().get(&id).cloned()
    }

    pub fn set_report(&self, id: Uuid, report: serde_json::Value) {
        self.reports.lock().unwrap().insert(id, report);
    }

    pub fn runtime(&self, id: Uuid) -> Runtime {
        self.runtime.lock().unwrap().get(&id).cloned().unwrap_or_default()
    }

    pub fn set_runtime(&self, id: Uuid, change: impl FnOnce(&mut Runtime)) {
        change(self.runtime.lock().unwrap().entry(id).or_default());
    }

    pub fn forget(&self, id: Uuid) {
        self.runtime.lock().unwrap().remove(&id);
        self.reports.lock().unwrap().remove(&id);
        self.applied_zoom.lock().unwrap().remove(&id);
    }

    pub fn inset(&self) -> f64 {
        *self.inset.lock().unwrap()
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneView {
    pub id: Uuid,
    pub name: String,
    pub off: bool,
    pub muted: bool,
    pub status: Status,
    pub started_at: Option<u64>,
    pub focused: bool,
    /// Relativo à webview do deck; `None` é conta escondida pelo modo ampliada.
    pub rect: Option<layout::Rect>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckView {
    pub panes: Vec<PaneView>,
    pub layout: LayoutMode,
    pub zoom: f64,
    pub stacked: bool,
    pub can_add: bool,
    pub removed: usize,
    pub fullscreen: bool,
    pub ultra: bool,
    pub reduce_motion: bool,
    /// Algum celular pareado com o companion.
    pub companion: bool,
    pub header: f64,
    pub top_bar: f64,
    pub bottom_bar: f64,
    #[serde(skip)]
    pub width: f64,
    #[serde(skip)]
    pub height: f64,
}

pub fn data_dir(app: &AppHandle) -> PathBuf {
    match std::env::var_os("DECK_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().app_data_dir().expect("sem pasta de dados do app"),
    }
}

/// Roda `f` na main thread depois que o comando atual voltar. No Windows, criar janela ou webview dentro
/// de um comando síncrono trava o app (o WebView2 espera a main thread, que está presa no comando).
/// O pedido sai de outra thread porque, chamado da própria main thread, o `run_on_main_thread` roda `f` na
/// hora, ainda dentro do comando; de fora, ele entra na fila do event loop. Uma thread só, para manter a ordem.
pub fn later(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    type Task = Box<dyn FnOnce() + Send>;
    static QUEUE: OnceLock<mpsc::Sender<Task>> = OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Task>();
        std::thread::spawn(move || rx.into_iter().for_each(|task| task()));
        tx
    });
    let handle = app.clone();
    let _ = queue.send(Box::new(move || {
        let app = handle.clone();
        let _ = handle.run_on_main_thread(move || f(&app));
    }));
}

/// Cria janela fora da main thread: o Tauri passa a criação para ela e espera, sem a criação acontecer
/// dentro de outro evento (no Windows, o WebView2 fica em branco quando cria aninhado).
pub fn off_main(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || f(&handle));
}

/// Para o que cria a página de uma conta ou das lives a partir de um evento (menu, IPC). Windows: fora da main
/// thread, como `off_main` (criar dentro do evento trava o WebView2). macOS: na main thread, depois do evento,
/// como `later` (o WKWebView só nasce na main thread, e fora dela `webkit::prepare` derruba o app).
pub fn create_pages(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    #[cfg(windows)]
    off_main(app, f);
    #[cfg(not(windows))]
    later(app, f);
}

pub fn main_window(app: &AppHandle) -> Option<Window> {
    app.get_window("main")
}

pub fn setup(app: &AppHandle) -> tauri::Result<()> {
    let dir = data_dir(app);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("deck.json");
    let config = DeckConfig::load(&path);
    config.save(&path)?;
    let (accounts, bounds, maximized) = (config.accounts.clone(), config.window, config.maximized);
    app.manage(Deck {
        config: Mutex::new(config),
        path,
        reports: Mutex::default(),
        runtime: Mutex::default(),
        inset: Mutex::new(0.0),
        applied_zoom: Mutex::default(),
        window: Mutex::new(bounds),
    });
    tauri::async_runtime::spawn(accounts::purge_pending(app.clone()));

    let mut builder = WindowBuilder::new(app, "main")
        .title("PokeIdle Deck")
        .min_inner_size(480.0, 360.0)
        .visible(false);
    builder = match bounds.filter(|b| fits_a_monitor(app, b)) {
        Some(b) => builder.position(b.x, b.y).inner_size(b.width, b.height),
        None => builder.inner_size(DEFAULT_SIZE.0, DEFAULT_SIZE.1).center(),
    };
    let window = builder.build()?;
    window.add_child(
        WebviewBuilder::new("deck", WebviewUrl::App("index.html".into())),
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(DEFAULT_SIZE.0, DEFAULT_SIZE.1),
    )?;
    for account in accounts.iter().filter(|a| !a.off) {
        accounts::spawn(&window, account)?;
    }
    if maximized {
        window.maximize()?;
    }
    window.show()?;
    refresh(app);

    let handle = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
            remember_bounds(&handle);
            refresh(&handle);
        }
        WindowEvent::Moved(_) => remember_bounds(&handle),
        // As janelas de lives só se escondem ao fechar: sem sair aqui, o deck seguiria rodando invisível.
        WindowEvent::CloseRequested { .. } => {
            save_window(&handle);
            handle.exit(0);
        }
        _ => {}
    });
    Ok(())
}

fn fits_a_monitor(app: &AppHandle, bounds: &WindowBounds) -> bool {
    let Ok(monitors) = app.available_monitors() else { return false };
    monitors.iter().any(|m| {
        let scale = m.scale_factor();
        let (x, y) = (m.position().x as f64 / scale, m.position().y as f64 / scale);
        let (w, h) = (m.size().width as f64 / scale, m.size().height as f64 / scale);
        bounds.x < x + w && bounds.x + bounds.width > x && bounds.y < y + h && bounds.y + bounds.height > y
    })
}

/// Guarda a posição em memória a cada movimento; o disco só é gravado ao fechar.
fn remember_bounds(app: &AppHandle) {
    let Some(window) = main_window(app) else { return };
    let normal = !window.is_fullscreen().unwrap_or(false)
        && !window.is_maximized().unwrap_or(false)
        && !window.is_minimized().unwrap_or(false);
    if !normal {
        return;
    }
    let (Ok(scale), Ok(position), Ok(size)) = (window.scale_factor(), window.outer_position(), window.inner_size()) else {
        return;
    };
    let position = position.to_logical::<f64>(scale);
    let size = size.to_logical::<f64>(scale);
    *app.state::<Deck>().window.lock().unwrap() =
        Some(WindowBounds { x: position.x, y: position.y, width: size.width, height: size.height });
}

pub fn save_window(app: &AppHandle) {
    let Some(window) = main_window(app) else { return };
    let maximized = window.is_maximized().unwrap_or(false);
    let deck = app.state::<Deck>();
    let bounds = *deck.window.lock().unwrap();
    deck.update(|config| {
        config.maximized = maximized;
        if bounds.is_some() {
            config.window = bounds;
        }
    });
}

/// Altura da barra de título que fica por cima do conteúdo. A janela do Tauri usa conteúdo de
/// tamanho cheio, e o WKWebView que fica embaixo da barra se desloca sozinho, desalinhando o deck.
/// No Windows a barra de título fica fora do conteúdo.
pub fn titlebar_inset(window: &Window) -> f64 {
    #[cfg(target_os = "macos")]
    {
        window.ns_window().map_or(0.0, |pointer| {
            let ns_window = unsafe { &*(pointer as *const objc2_app_kit::NSWindow) };
            let Some(content) = ns_window.contentView() else { return 0.0 };
            (content.frame().size.height - ns_window.contentLayoutRect().size.height).max(0.0)
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        0.0
    }
}

pub fn view(app: &AppHandle) -> Option<DeckView> {
    let window = main_window(app)?;
    let scale = window.scale_factor().ok()?;
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    let fullscreen = window.is_fullscreen().unwrap_or(false);
    let deck = app.state::<Deck>();
    let companion = crate::companion::active(app);
    let height = size.height - deck.inset();
    let area = layout::Rect {
        x: 0.0,
        y: TOP_BAR,
        w: size.width,
        h: (height - TOP_BAR - BOTTOM_BAR).max(0.0),
    };
    Some(deck.read(|config| {
        let focused = config.focused.and_then(|id| config.accounts.iter().position(|a| a.id == id));
        let rects = layout::arrange(config.layout, config.accounts.len(), focused, area, config.stacked, GAP);
        let panes = config
            .accounts
            .iter()
            .zip(rects)
            .map(|(account, rect)| {
                let runtime = deck.runtime(account.id);
                PaneView {
                    id: account.id,
                    name: account.name.clone(),
                    off: account.off,
                    muted: account.muted,
                    status: if account.off { Status::Off } else { runtime.status },
                    started_at: runtime.started_at,
                    focused: config.layout == LayoutMode::Focus && config.focused == Some(account.id),
                    rect,
                }
            })
            .collect();
        DeckView {
            panes,
            layout: config.layout,
            zoom: config.zoom,
            stacked: config.stacked,
            can_add: config.accounts.len() < MAX_ACCOUNTS,
            removed: config.removed.len(),
            fullscreen,
            ultra: config.ultra,
            reduce_motion: config.reduce_motion,
            companion,
            header: HEADER,
            top_bar: TOP_BAR,
            bottom_bar: BOTTOM_BAR,
            width: size.width,
            height,
        }
    }))
}

/// Põe cada webview no lugar (ou esconde), aplica o zoom e avisa a página do deck. Main thread.
pub fn refresh(app: &AppHandle) {
    let Some(window) = main_window(app) else { return };
    let deck = app.state::<Deck>();
    *deck.inset.lock().unwrap() = titlebar_inset(&window);
    let Some(view) = view(app) else { return };
    let inset = deck.inset();
    if let Some(webview) = app.get_webview("deck") {
        let _ = webview.set_bounds(Rect {
            position: LogicalPosition::new(0.0, inset).into(),
            size: LogicalSize::new(view.width, view.height).into(),
        });
    }
    for pane in &view.panes {
        let Some(webview) = app.get_webview(&accounts::label(&pane.id)) else { continue };
        match pane.rect {
            Some(r) if !pane.off => {
                let _ = webview.set_bounds(Rect {
                    position: LogicalPosition::new(r.x, inset + r.y + HEADER).into(),
                    size: LogicalSize::new(r.w, (r.h - HEADER).max(0.0)).into(),
                });
                let _ = webview.show();
            }
            _ => {
                let _ = webview.hide();
            }
        }
        // Nenhum lock fica preso durante a chamada ao WebView2, que pode processar mensagens no meio e
        // voltar a este refresh por dentro.
        let changed = deck.applied_zoom.lock().unwrap().insert(pane.id, view.zoom) != Some(view.zoom);
        if changed {
            let _ = webview.set_zoom(view.zoom);
        }
    }
    let _ = app.emit_to("deck", "deck", &view);
    crate::menus::sync_app_menu(app);
}

/// Para quem não está na main thread (o autoteste, os diálogos).
pub fn refresh_later(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || refresh(&handle));
}
