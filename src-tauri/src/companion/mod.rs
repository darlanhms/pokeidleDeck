//! O companion no celular (docs/companion.md): o deck fala com a PWA por um relay da Cloudflare que só repassa
//! bytes cifrados, e manda os alertas de captura por Web Push. Tudo o que importa fica aqui, em `companion.json`.

mod crypto;
mod push;

use crate::deck::{self, Deck};
use futures_util::{SinkExt, StreamExt};
use p256::SecretKey;
use push::Subscription;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Mutex,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, Webview, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::{mpsc, Notify};
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

/// O deck de desenvolvimento fala com o relay local (`npm run companion`), para não mexer no de quem usa.
#[cfg(debug_assertions)]
const DEFAULT_URL: &str = "http://localhost:8787";
#[cfg(not(debug_assertions))]
const DEFAULT_URL: &str = "https://pokeidle-companion.balaclava.workers.dev";
const WINDOW: &str = "companion";
const MAX_EVENTS: usize = 80;
/// Sem conexão com o jogo por tanto tempo, a conta "caiu" (uma reconexão rápida não conta).
const DOWN_AFTER_MS: u64 = 90_000;
const STATE_EVERY: Duration = Duration::from_secs(2);

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    room: String,
    key: String,
    vapid: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    phones: Vec<Phone>,
    #[serde(default)]
    alerts: Alerts,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Phone {
    public: String,
    name: String,
    paired_at: u64,
    #[serde(default)]
    push: Option<Subscription>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
struct Alerts {
    shiny: bool,
    nota_min: Option<f64>,
    sem_itens: bool,
    morte: bool,
    venda: bool,
    leilao: bool,
    caiu: bool,
    pvp: bool,
}

impl Default for Alerts {
    fn default() -> Self {
        Self { shiny: true, nota_min: Some(3.5), sem_itens: true, morte: false, venda: true, leilao: true, caiu: true, pvp: false }
    }
}

impl Alerts {
    fn from_json(v: &serde_json::Value, current: &Alerts) -> Alerts {
        let flag = |k: &str, d: bool| v.get(k).and_then(|x| x.as_bool()).unwrap_or(d);
        let nota_min = match v.get("notaMin") {
            Some(serde_json::Value::Null) => None,
            Some(n) => n.as_f64().filter(|n| (0.0..=10.0).contains(n)),
            None => current.nota_min,
        };
        Alerts {
            shiny: flag("shiny", current.shiny),
            nota_min,
            sem_itens: flag("semItens", current.sem_itens),
            morte: flag("morte", current.morte),
            venda: flag("venda", current.venda),
            leilao: flag("leilao", current.leilao),
            caiu: flag("caiu", current.caiu),
            pvp: flag("pvp", current.pvp),
        }
    }

    fn wants(&self, event: &serde_json::Value) -> bool {
        match event.get("tipo").and_then(|t| t.as_str()) {
            Some("captura") => {
                let shiny = event.get("shiny").and_then(|v| v.as_bool()).unwrap_or(false);
                let nota = event.get("nota").and_then(|v| v.as_f64());
                (self.shiny && shiny) || self.nota_min.zip(nota).is_some_and(|(min, n)| n >= min)
            }
            Some("semItens") => self.sem_itens,
            Some("morte") => self.morte,
            Some("venda") => self.venda,
            Some("leilao") => self.leilao,
            Some("caiu") => self.caiu,
            Some("pvp") => self.pvp,
            _ => false,
        }
    }
}

impl Store {
    fn fresh() -> Self {
        Self {
            room: crypto::b64u(&crypto::random::<16>()),
            key: crypto::secret_to_b64u(&crypto::new_secret()),
            vapid: crypto::secret_to_b64u(&crypto::new_secret()),
            url: None,
            phones: Vec::new(),
            alerts: Alerts::default(),
        }
    }

    fn url(&self) -> String {
        std::env::var("DECK_COMPANION_URL").ok().or_else(|| self.url.clone()).unwrap_or_else(|| DEFAULT_URL.to_owned())
    }
}

struct Peer {
    public: String,
    session: crypto::Session,
}

#[derive(Default)]
struct Inner {
    store: Option<Store>,
    path: PathBuf,
    pairing: Option<[u8; 16]>,
    peers: HashMap<String, Peer>,
    events: VecDeque<serde_json::Value>,
    /// Desde quando cada conta está sem conexão com o jogo, e se o "caiu" já foi avisado.
    down: HashMap<Uuid, (u64, bool)>,
    last_state: Option<serde_json::Value>,
    outbox: Option<mpsc::UnboundedSender<String>>,
    relay: RelayStatus,
}

#[derive(Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
enum RelayStatus {
    #[default]
    Off,
    Connecting,
    On,
}

#[derive(Default)]
pub struct Companion {
    inner: Mutex<Inner>,
    wake: Notify,
}

impl Companion {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.inner.lock().unwrap())
    }

    fn wanted(&self) -> bool {
        self.with(|i| i.pairing.is_some() || i.store.as_ref().is_some_and(|s| !s.phones.is_empty()))
    }
}

impl Inner {
    fn store(&mut self) -> &mut Store {
        self.store.get_or_insert_with(Store::fresh)
    }

    fn save(&mut self) {
        let path = self.path.clone();
        let text = serde_json::to_string_pretty(self.store()).unwrap_or_default();
        if let Err(err) = std::fs::write(&path, text) {
            eprintln!("[companion] não salvou {}: {err}", path.display());
        }
    }

    fn secret(&mut self) -> Option<SecretKey> {
        crypto::secret_from_b64u(&self.store().key).ok()
    }

    fn send_to(&mut self, peer: &str, message: serde_json::Value) {
        let Some(sealed) = self.peers.get_mut(peer).map(|p| p.session.seal(&message)) else { return };
        self.frame(peer, serde_json::json!({ "t": "msg", "c": sealed }));
    }

    fn broadcast(&mut self, message: &serde_json::Value) {
        let ids: Vec<String> = self.peers.keys().cloned().collect();
        for id in ids {
            self.send_to(&id, message.clone());
        }
    }

    fn frame(&self, to: &str, d: serde_json::Value) {
        if let Some(outbox) = &self.outbox {
            let _ = outbox.send(serde_json::json!({ "to": to, "d": d }).to_string());
        }
    }

    fn config_for(&mut self, peer: &str) -> serde_json::Value {
        let public = self.peers.get(peer).map(|p| p.public.clone());
        let store = self.store().clone();
        let vapid = crypto::secret_from_b64u(&store.vapid).map(|k| crypto::b64u(&crypto::public_raw(&k.public_key())));
        let push = store.phones.iter().any(|p| Some(&p.public) == public.as_ref() && p.push.is_some());
        serde_json::json!({ "t": "config", "vapid": vapid.unwrap_or_default(), "alertas": alerts_json(&store.alerts), "push": push })
    }
}

fn alerts_json(alerts: &Alerts) -> serde_json::Value {
    serde_json::to_value(alerts).unwrap_or_default()
}

pub fn active(app: &AppHandle) -> bool {
    app.state::<Companion>().with(|i| i.store.as_ref().is_some_and(|s| !s.phones.is_empty()))
}

pub fn load(app: &AppHandle) {
    let path = deck::data_dir(app).join("companion.json");
    let store = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Store>(&t).ok());
    let companion = app.state::<Companion>();
    companion.with(|i| {
        i.path = path;
        i.store = store;
    });
    let handle = app.clone();
    tauri::async_runtime::spawn(relay_loop(handle.clone()));
    tauri::async_runtime::spawn(state_loop(handle));
}

// ---------- Relay ----------

async fn relay_loop(app: AppHandle) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let companion = app.state::<Companion>();
        if !companion.wanted() {
            set_status(&app, RelayStatus::Off);
            companion.wake.notified().await;
            continue;
        }
        set_status(&app, RelayStatus::Connecting);
        let (url, room) = companion.with(|i| {
            let store = i.store().clone();
            (store.url(), store.room)
        });
        let ws_url = format!("{}/relay/{room}?role=deck", url.replacen("https://", "wss://", 1).replacen("http://", "ws://", 1));
        match tokio_tungstenite::connect_async(ws_url.as_str()).await {
            Ok((socket, _)) => {
                backoff = Duration::from_secs(1);
                set_status(&app, RelayStatus::On);
                run_socket(&app, socket).await;
            }
            Err(err) => eprintln!("[companion] relay: {err}"),
        }
        companion.with(|i| {
            i.outbox = None;
            i.peers.clear();
        });
        set_status(&app, RelayStatus::Connecting);
        tokio::select! {
            _ = tokio::time::sleep(backoff) => {}
            _ = companion.wake.notified() => {}
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

async fn run_socket(
    app: &AppHandle,
    socket: tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
) {
    let companion = app.state::<Companion>();
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    companion.with(|i| i.outbox = Some(tx));
    let mut ping = tokio::time::interval(Duration::from_secs(30));
    loop {
        tokio::select! {
            incoming = stream.next() => match incoming {
                Some(Ok(Message::Text(text))) => on_relay(app, &text),
                Some(Ok(Message::Ping(data))) => { let _ = sink.send(Message::Pong(data)).await; }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                Some(Ok(_)) => {}
            },
            outgoing = rx.recv() => match outgoing {
                Some(text) => if sink.send(Message::Text(text.into())).await.is_err() { return },
                None => return,
            },
            _ = ping.tick() => if sink.send(Message::Ping(Vec::new().into())).await.is_err() { return },
            _ = companion.wake.notified() => if !companion.wanted() {
                let _ = sink.close().await;
                return;
            },
        }
    }
}

fn set_status(app: &AppHandle, status: RelayStatus) {
    let changed = app.state::<Companion>().with(|i| std::mem::replace(&mut i.relay, status) != status);
    if changed {
        let _ = app.emit_to(WINDOW, "companion-changed", ());
    }
}

fn on_relay(app: &AppHandle, text: &str) {
    let Ok(frame) = serde_json::from_str::<serde_json::Value>(text) else { return };
    let Some(from) = frame.get("from").and_then(|f| f.as_str()).map(str::to_owned) else { return };
    let companion = app.state::<Companion>();
    if let Some(ev) = frame.get("ev").and_then(|e| e.as_str()) {
        if ev == "leave" {
            companion.with(|i| i.peers.remove(&from));
        }
        return;
    }
    let Some(d) = frame.get("d") else { return };
    match d.get("t").and_then(|t| t.as_str()) {
        Some("hello") => hello(app, &from, d),
        Some("msg") => {
            let message = companion.with(|i| {
                let c = d.get("c").and_then(|c| c.as_str())?;
                i.peers.get_mut(&from)?.session.open(c)
            });
            if let Some(message) = message {
                on_message(app, &from, &message);
            }
        }
        _ => {}
    }
}

fn hello(app: &AppHandle, from: &str, d: &serde_json::Value) {
    let field = |k: &str| d.get(k).and_then(|v| v.as_str()).map(str::to_owned);
    let (Some(public), Some(n_phone)) = (field("pub"), field("n")) else { return };
    let (Ok(public_raw), Ok(n_phone)) = (crypto::from_b64u(&public), crypto::from_b64u(&n_phone)) else { return };
    let Ok(phone_key) = crypto::parse_public(&public_raw) else { return };
    let companion = app.state::<Companion>();
    let accepted = companion.with(|i| {
        let known = i.store().phones.iter().any(|p| p.public == public);
        if known {
            return Ok(false);
        }
        let proof = field("proof").and_then(|p| crypto::from_b64u(&p).ok());
        match (i.pairing, proof) {
            (Some(secret), Some(proof)) if crypto::proof_ok(&secret, &public_raw, &proof) => {
                let name = field("nome").filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Celular".into());
                i.store().phones.push(Phone { public: public.clone(), name, paired_at: deck::now_ms(), push: None });
                i.save();
                Ok(true)
            }
            (Some(_), Some(_)) => Err("o QR expirou: abra o pareamento no deck de novo"),
            _ => Err("este aparelho não está pareado com o deck"),
        }
    });
    let paired_now = match accepted {
        Ok(paired_now) => paired_now,
        Err(motivo) => {
            companion.with(|i| i.frame(from, serde_json::json!({ "t": "recusado", "motivo": motivo })));
            return;
        }
    };
    let Some(secret) = companion.with(|i| i.secret()) else { return };
    let n_deck: [u8; 16] = crypto::random();
    let room = companion.with(|i| crypto::from_b64u(&i.store().room).unwrap_or_default());
    let key = crypto::session_key(&crypto::ecdh(&secret, &phone_key), &room, &n_deck, &n_phone);
    let state = accounts_state(app);
    companion.with(|i| {
        i.frame(from, serde_json::json!({ "t": "hello", "v": 1, "n": crypto::b64u(&n_deck) }));
        i.peers.insert(from.to_owned(), Peer { public, session: crypto::Session::new(&key) });
        let config = i.config_for(from);
        i.send_to(from, config);
        i.last_state = Some(state.clone());
        i.send_to(from, state);
        let list: Vec<_> = i.events.iter().cloned().collect();
        i.send_to(from, serde_json::json!({ "t": "eventos", "lista": list }));
    });
    if paired_now {
        deck::refresh_later(app);
        let _ = app.emit_to(WINDOW, "companion-changed", ());
    }
}

fn on_message(app: &AppHandle, from: &str, message: &serde_json::Value) {
    let companion = app.state::<Companion>();
    match message.get("t").and_then(|t| t.as_str()) {
        Some("push") => {
            let sub = message.get("sub").and_then(|s| serde_json::from_value::<Subscription>(s.clone()).ok());
            companion.with(|i| {
                let Some(public) = i.peers.get(from).map(|p| p.public.clone()) else { return };
                if let Some(phone) = i.store().phones.iter_mut().find(|p| p.public == public) {
                    phone.push = sub;
                }
                i.save();
                let config = i.config_for(from);
                i.send_to(from, config);
            });
            let _ = app.emit_to(WINDOW, "companion-changed", ());
        }
        Some("alertas") => {
            let current = companion.with(|i| i.store().alerts.clone());
            set_alerts(app, Alerts::from_json(message, &current));
        }
        Some("teste") => {
            let target = companion.with(|i| {
                let public = i.peers.get(from)?.public.clone();
                i.store().phones.iter().find(|p| p.public == public).cloned()
            });
            if let Some(phone) = target {
                let body = serde_json::json!({ "title": "PokeIdle Deck", "body": "As notificações estão funcionando.", "tag": "teste" });
                notify(app, vec![phone], body);
            }
        }
        _ => {}
    }
}

fn set_alerts(app: &AppHandle, alerts: Alerts) {
    app.state::<Companion>().with(|i| {
        i.store().alerts = alerts;
        i.save();
        let ids: Vec<String> = i.peers.keys().cloned().collect();
        for id in ids {
            let config = i.config_for(&id);
            i.send_to(&id, config);
        }
    });
    let _ = app.emit_to(WINDOW, "companion-changed", ());
}

// ---------- Estado das contas ----------

async fn state_loop(app: AppHandle) {
    let mut tick = tokio::time::interval(STATE_EVERY);
    loop {
        tick.tick().await;
        watch_connections(&app);
        let companion = app.state::<Companion>();
        if companion.with(|i| i.peers.is_empty() && i.last_state.is_some()) {
            continue;
        }
        let state = accounts_state(&app);
        companion.with(|i| {
            if i.last_state.as_ref() != Some(&state) {
                i.last_state = Some(state.clone());
                i.broadcast(&state);
            }
        });
    }
}

fn accounts_state(app: &AppHandle) -> serde_json::Value {
    let deck = app.state::<Deck>();
    let contas: Vec<_> = deck.accounts().into_iter().map(|a| account_json(app, &deck, &a)).collect();
    serde_json::json!({ "t": "estado", "contas": contas })
}

fn account_json(app: &AppHandle, deck: &Deck, a: &crate::config::Account) -> serde_json::Value {
    let report = if a.off { serde_json::Value::Null } else { deck.last_report(a.id).unwrap_or_default() };
    let game = report.get("game").filter(|g| !g.is_null());
    let pick = |k: &str| game.and_then(|g| g.get(k)).cloned().unwrap_or(serde_json::Value::Null);
    let connected = report.get("connected").and_then(|v| v.as_bool()).unwrap_or(false);
    let restock = report.get("restock");
    let have = |k: &str| -> Option<u64> {
        let list = restock?.get(k)?.as_array()?;
        Some(list.iter().filter_map(|x| x.get("have").and_then(|h| h.as_u64())).sum())
    };
    let estoque = restock.filter(|r| r.get("connected").and_then(|c| c.as_bool()).unwrap_or(false)).map(|r| {
        serde_json::json!({
            "recompra": a.restock.on,
            "pausada": r.get("paused").and_then(|p| p.as_bool()).unwrap_or(false),
            "bolas": have("balls"),
            "pocoes": have("potions"),
            "revives": have("revives"),
        })
    });
    let runtime = deck.runtime(a.id);
    serde_json::json!({
        "id": a.id,
        "nome": a.name,
        "off": a.off,
        "conectada": connected,
        "login": report.get("login").and_then(|v| v.as_bool()).unwrap_or(false),
        "rodandoDesde": if a.off { None } else { runtime.started_at },
        "nick": pick("nick"),
        "nivel": pick("nivel"),
        "nivelPct": pick("nivelPct"),
        "ouro": report.get("gold").cloned().filter(|g| !g.is_null()).unwrap_or_else(|| pick("ouro")),
        "gemas": pick("gemas"),
        "local": if connected { pick("local") } else { serde_json::Value::Null },
        "achados": if connected { pick("achados") } else { serde_json::Value::Null },
        "pvp": pick("pvp"),
        "time": pick("time"),
        "sessao": pick("sessao"),
        "estoque": estoque,
        "lives": if a.off { None } else { crate::lives::summary(app, a.id) },
    })
}

/// Uma conta ligada que perde a conexão com o jogo por mais de `DOWN_AFTER_MS` gera "caiu"; ao voltar, "voltou".
fn watch_connections(app: &AppHandle) {
    let deck = app.state::<Deck>();
    let now = deck::now_ms();
    let mut fired = Vec::new();
    let companion = app.state::<Companion>();
    companion.with(|i| {
        let accounts = deck.accounts();
        i.down.retain(|id, _| accounts.iter().any(|a| a.id == *id && !a.off));
        for a in accounts.iter().filter(|a| !a.off) {
            let report = deck.last_report(a.id);
            let Some(report) = report else { continue };
            let connected = report.get("connected").and_then(|v| v.as_bool()).unwrap_or(false);
            let login = report.get("login").and_then(|v| v.as_bool()).unwrap_or(false);
            match (connected, i.down.get(&a.id).copied()) {
                (true, Some((_, warned))) => {
                    i.down.remove(&a.id);
                    if warned {
                        fired.push((a.id, a.name.clone(), "voltou", "voltou a jogar".to_owned()));
                    }
                }
                (false, None) => {
                    i.down.insert(a.id, (now, false));
                }
                (false, Some((since, false))) if now.saturating_sub(since) >= DOWN_AFTER_MS => {
                    i.down.insert(a.id, (since, true));
                    let why = if login { "caiu na tela de login" } else { "perdeu a conexão com o jogo" };
                    fired.push((a.id, a.name.clone(), "caiu", why.to_owned()));
                }
                _ => {}
            }
        }
    });
    for (id, conta, tipo, texto) in fired {
        record(app, id, &conta, serde_json::json!({ "tipo": tipo, "texto": texto }));
    }
}

// ---------- Eventos ----------

/// Chamado pela página do jogo a cada acontecimento (captura, time caído, venda…). A conta vem do rótulo da
/// webview, não do que a página diz.
#[tauri::command]
pub fn account_event(app: AppHandle, webview: Webview, event: serde_json::Value) {
    let Some(id) = crate::accounts::id_from_label(webview.label()) else { return };
    let Some(tipo) = event.get("tipo").and_then(|t| t.as_str()) else { return };
    if !matches!(tipo, "captura" | "semItens" | "morte" | "venda" | "leilao" | "nivel" | "evolucao" | "boss" | "pvp") {
        return;
    }
    let conta = app.state::<Deck>().accounts().into_iter().find(|a| a.id == id).map(|a| a.name).unwrap_or_default();
    record(&app, id, &conta, event);
}

fn record(app: &AppHandle, id: Uuid, conta: &str, mut event: serde_json::Value) {
    let Some(map) = event.as_object_mut() else { return };
    map.retain(|k, v| k != "texto" || v.is_string());
    let texto = match map.get("tipo").and_then(|t| t.as_str()) {
        Some("captura") => capture_text(map),
        _ => map.get("texto").and_then(|t| t.as_str()).unwrap_or_default().to_owned(),
    };
    let now = deck::now_ms();
    map.insert("texto".into(), texto.into());
    map.insert("id".into(), format!("{id}-{now}-{}", crypto::b64u(&crypto::random::<4>())).into());
    map.insert("contaId".into(), id.to_string().into());
    map.insert("conta".into(), conta.into());
    map.insert("em".into(), now.into());
    let mut message = event.clone();
    message.as_object_mut().map(|m| m.insert("t".into(), "evento".into()));
    let companion = app.state::<Companion>();
    let (wanted, phones) = companion.with(|i| {
        i.events.push_front(event.clone());
        i.events.truncate(MAX_EVENTS);
        i.broadcast(&message);
        let store = i.store.clone();
        (store.as_ref().is_some_and(|s| s.alerts.wants(&event)), store.map(|s| s.phones).unwrap_or_default())
    });
    if wanted {
        notify(app, phones, push_body(&event));
    }
}

fn capture_text(map: &serde_json::Map<String, serde_json::Value>) -> String {
    let nome = map.get("nome").and_then(|v| v.as_str()).unwrap_or("?");
    let nivel = map.get("nivel").and_then(|v| v.as_u64()).unwrap_or(0);
    let shiny = if map.get("shiny").and_then(|v| v.as_bool()).unwrap_or(false) { " ✨ shiny" } else { "" };
    let nota = map.get("nota").and_then(|v| v.as_f64()).map(|n| format!(", nota {}", decimal(n))).unwrap_or_default();
    let depot = if map.get("depot").and_then(|v| v.as_bool()).unwrap_or(false) { " (foi para o Depot)" } else { "" };
    format!("pegou {nome}{shiny} nv {nivel}{nota}{depot}")
}

fn push_body(event: &serde_json::Value) -> serde_json::Value {
    let get = |k: &str| event.get(k).and_then(|v| v.as_str()).unwrap_or_default();
    let title = match get("tipo") {
        "captura" => {
            let shiny = event.get("shiny").and_then(|v| v.as_bool()).unwrap_or(false);
            match (shiny, event.get("nota").and_then(|v| v.as_f64())) {
                (true, _) => "✨ Shiny!".to_owned(),
                (false, Some(n)) => format!("Nota {}!", decimal(n)),
                _ => "Captura".to_owned(),
            }
        }
        "semItens" => "Auto-hunt parou".to_owned(),
        "morte" => "O time caiu".to_owned(),
        "venda" => "Venda no mercado".to_owned(),
        "leilao" => "Lance superado".to_owned(),
        "caiu" => "Conta caiu".to_owned(),
        "pvp" if event.get("venci").and_then(|v| v.as_bool()).unwrap_or(false) => "PvP: vitória".to_owned(),
        "pvp" => "PvP: derrota".to_owned(),
        other => other.to_owned(),
    };
    serde_json::json!({ "title": title, "body": format!("{}: {}", get("conta"), get("texto")), "tag": get("id") })
}

fn decimal(n: f64) -> String {
    format!("{n:.1}").replace('.', ",")
}

fn notify(app: &AppHandle, phones: Vec<Phone>, body: serde_json::Value) {
    let targets: Vec<_> = phones.into_iter().filter_map(|p| p.push.map(|s| (p.public, s))).collect();
    if targets.is_empty() {
        return;
    }
    let Some(vapid) = app.state::<Companion>().with(|i| crypto::secret_from_b64u(&i.store().vapid).ok()) else { return };
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        for (public, sub) in targets {
            match push::send(&vapid, &sub, &body) {
                push::Outcome::Sent => {}
                push::Outcome::Gone => app.state::<Companion>().with(|i| {
                    if let Some(phone) = i.store().phones.iter_mut().find(|p| p.public == public && p.push.as_ref() == Some(&sub)) {
                        phone.push = None;
                    }
                    i.save();
                }),
                push::Outcome::Failed(err) => eprintln!("[companion] push: {err}"),
            }
        }
    });
}

// ---------- Janela do deck ----------

pub fn open(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.set_focus();
        return;
    }
    let companion = app.state::<Companion>();
    companion.with(|i| {
        i.pairing = Some(crypto::random());
        if !i.path.exists() {
            i.save();
        }
    });
    companion.wake.notify_one();
    let link = link_file(app);
    if let Some(url) = companion_state(app.clone()).link {
        let _ = std::fs::write(&link, url);
    }
    deck::off_main(app, move |app| {
        let result = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::App("companion.html".into()))
            .title("Companion")
            .inner_size(440.0, 640.0)
            .min_inner_size(380.0, 520.0)
            .center()
            .build();
        match result {
            Ok(window) => {
                let handle = app.clone();
                window.on_window_event(move |event| {
                    if let tauri::WindowEvent::Destroyed = event {
                        let companion = handle.state::<Companion>();
                        companion.with(|i| i.pairing = None);
                        companion.wake.notify_one();
                        let _ = std::fs::remove_file(link_file(&handle));
                    }
                });
            }
            Err(err) => eprintln!("[companion] não abriu a janela: {err}"),
        }
    });
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    relay: RelayStatus,
    link: Option<String>,
    qr: Option<String>,
    phones: Vec<PhoneView>,
    alerts: Alerts,
    url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PhoneView {
    public: String,
    name: String,
    paired_at: u64,
    push: bool,
    online: bool,
}

#[tauri::command]
pub fn companion_state(app: AppHandle) -> View {
    app.state::<Companion>().with(|i| {
        let pairing = i.pairing;
        let online: Vec<String> = i.peers.values().map(|p| p.public.clone()).collect();
        let store = i.store().clone();
        let deck_public = crypto::secret_from_b64u(&store.key).map(|k| crypto::b64u(&crypto::public_raw(&k.public_key())));
        let link = pairing.zip(deck_public.ok()).map(|(secret, public)| {
            format!("{}/#v=1&r={}&k={public}&p={}", store.url(), store.room, crypto::b64u(&secret))
        });
        let qr = link.as_deref().and_then(qr_svg);
        View {
            relay: i.relay,
            link,
            qr,
            phones: store
                .phones
                .iter()
                .map(|p| PhoneView {
                    public: p.public.clone(),
                    name: p.name.clone(),
                    paired_at: p.paired_at,
                    push: p.push.is_some(),
                    online: online.contains(&p.public),
                })
                .collect(),
            alerts: store.alerts.clone(),
            url: store.url(),
        }
    })
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Action {
    Unpair { public: String },
    Alerts { alerts: serde_json::Value },
    NewQr,
}

#[tauri::command]
pub fn companion_action(app: AppHandle, action: Action) {
    let companion = app.state::<Companion>();
    match action {
        Action::Unpair { public } => {
            companion.with(|i| {
                i.store().phones.retain(|p| p.public != public);
                i.save();
                let gone: Vec<String> = i.peers.iter().filter(|(_, p)| p.public == public).map(|(id, _)| id.clone()).collect();
                for id in gone {
                    i.peers.remove(&id);
                    i.frame(&id, serde_json::json!({ "t": "recusado", "motivo": "o deck desfez o pareamento" }));
                }
            });
            companion.wake.notify_one();
            deck::refresh_later(&app);
        }
        Action::Alerts { alerts } => {
            let current = companion.with(|i| i.store().alerts.clone());
            set_alerts(&app, Alerts::from_json(&alerts, &current));
            return;
        }
        Action::NewQr => companion.with(|i| i.pairing = Some(crypto::random())),
    }
    let _ = app.emit_to(WINDOW, "companion-changed", ());
}

/// O link do QR em vigor, para parear sem estar na frente do deck (`pokeidle-deck --parear`). Some ao fechar a janela.
fn link_file(app: &AppHandle) -> PathBuf {
    deck::data_dir(app).join("pareamento.txt")
}

fn qr_svg(text: &str) -> Option<String> {
    let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
    Some(
        code.render::<qrcode::render::svg::Color>()
            .min_dimensions(240, 240)
            .dark_color(qrcode::render::svg::Color("#000000"))
            .light_color(qrcode::render::svg::Color("#ffffff"))
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn capture(shiny: bool, nota: Option<f64>) -> serde_json::Value {
        serde_json::json!({ "tipo": "captura", "nome": "Gible", "nivel": 30, "shiny": shiny, "nota": nota, "depot": false })
    }

    #[test]
    fn alerts_follow_the_rules() {
        let alerts = Alerts::default();
        assert!(!alerts.wants(&capture(false, Some(3.2))));
        assert!(!alerts.wants(&capture(false, None)));
        assert!(alerts.wants(&capture(false, Some(3.704))));
        assert!(alerts.wants(&capture(true, Some(1.0))));
        assert!(alerts.wants(&serde_json::json!({ "tipo": "semItens" })));
        assert!(!alerts.wants(&serde_json::json!({ "tipo": "morte" })));
        assert!(!alerts.wants(&serde_json::json!({ "tipo": "nivel" })));
        assert!(!alerts.wants(&serde_json::json!({ "tipo": "pvp", "venci": true })));
        let pvp = Alerts::from_json(&serde_json::json!({ "pvp": true }), &alerts);
        assert!(pvp.wants(&serde_json::json!({ "tipo": "pvp", "venci": false })));
        let off = Alerts::from_json(&serde_json::json!({ "shiny": false, "notaMin": null, "semItens": false }), &alerts);
        assert!(!off.wants(&capture(true, Some(9.0))));
        assert!(!off.wants(&serde_json::json!({ "tipo": "semItens" })));
        assert!(off.venda, "o que não veio fica como estava");
    }

    #[test]
    fn capture_text_and_push_title() {
        let event = capture(false, Some(3.704));
        assert_eq!(capture_text(event.as_object().unwrap()), "pegou Gible nv 30, nota 3,7");
        let mut shiny = capture(true, Some(3.7));
        shiny["texto"] = "pegou Gible ✨ shiny nv 30, nota 3,7".into();
        shiny["conta"] = "Conta 1".into();
        let body = push_body(&shiny);
        assert_eq!(body["title"], "✨ Shiny!");
        assert_eq!(body["body"], "Conta 1: pegou Gible ✨ shiny nv 30, nota 3,7");
        assert_eq!(push_body(&capture(false, Some(3.704)))["title"], "Nota 3,7!");
    }

    #[test]
    fn old_alert_files_still_load() {
        let old: Alerts = serde_json::from_str(r#"{"shiny":false,"notaMin":4.2}"#).unwrap();
        assert!(!old.shiny && old.nota_min == Some(4.2) && old.sem_itens && old.caiu && !old.pvp);
    }
}
