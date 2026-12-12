//! Local bridge for pokeidle-mcp (github.com/darlanhms/pokeidle-mcp).
//!
//! Off unless `mcp-bridge.json` (`{ "port": <u16>, "token": "<secret>" }`) exists in the deck's data folder; there
//! is no setting in the UI. When on, it listens on 127.0.0.1 only and answers read-only GETs that carry the token.
//! Requests from web pages (with an `Origin` header) or with a foreign `Host` are refused, so a site open in a
//! browser cannot reach it. It never sends anything to the game.

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const CONFIG_FILE: &str = "mcp-bridge.json";
const SERVER_DATA_JS: &str = include_str!("../scripts/server-data.js");
const MARKET_JS: &str = include_str!("../scripts/market.js");
const MAX_HEAD_BYTES: usize = 8 * 1024;

#[derive(Deserialize)]
struct BridgeConfig {
    port: u16,
    token: String,
}

fn config_path(app: &AppHandle) -> PathBuf {
    crate::deck::data_dir(app).join(CONFIG_FILE)
}

fn read_config(app: &AppHandle) -> Option<BridgeConfig> {
    let text = std::fs::read_to_string(config_path(app)).ok()?;
    match serde_json::from_str::<BridgeConfig>(&text) {
        Ok(config) if config.token.len() >= 16 => Some(config),
        Ok(_) => {
            eprintln!("[mcp-bridge] token in {CONFIG_FILE} is shorter than 16 characters; bridge stays off");
            None
        }
        Err(e) => {
            eprintln!("[mcp-bridge] invalid {CONFIG_FILE}: {e}; bridge stays off");
            None
        }
    }
}

/// Page scripts for the game accounts: only injected when the bridge is enabled.
pub fn scripts(app: &AppHandle) -> Vec<String> {
    if config_path(app).exists() {
        vec![SERVER_DATA_JS.to_owned(), MARKET_JS.to_owned()]
    } else {
        Vec::new()
    }
}

pub fn start(app: &AppHandle) {
    let Some(config) = read_config(app) else { return };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let listener = match TcpListener::bind(("127.0.0.1", config.port)).await {
            Ok(listener) => listener,
            Err(e) => {
                eprintln!("[mcp-bridge] could not listen on 127.0.0.1:{}: {e}", config.port);
                return;
            }
        };
        loop {
            let Ok((stream, _)) = listener.accept().await else { continue };
            let app = app.clone();
            let token = config.token.clone();
            let port = config.port;
            tauri::async_runtime::spawn(async move {
                let _ = serve(stream, &app, &token, port).await;
            });
        }
    });
}

struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

async fn serve(mut stream: TcpStream, app: &AppHandle, token: &str, port: u16) -> std::io::Result<()> {
    let (status, body) = match tokio::time::timeout(Duration::from_secs(5), read_head(&mut stream)).await {
        Ok(Some(request)) => route(app, &request, token, port).await,
        _ => (400, error("bad request")),
    };
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        _ => "Service Unavailable",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

async fn read_head(stream: &mut TcpStream) -> Option<Request> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    while !buffer.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 || buffer.len() + read > MAX_HEAD_BYTES {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    parse_head(&String::from_utf8(buffer).ok()?)
}

fn parse_head(text: &str) -> Option<Request> {
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let headers = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect();
    Some(Request { method, path, headers })
}

/// Every check a request must pass before anything is read from the game page.
fn refusal(request: &Request, token: &str, port: u16) -> Option<(u16, String)> {
    // Browsers always send Origin on these requests; the MCP never does.
    if request.header("origin").is_some() {
        return Some((403, error("requests from web pages are not allowed")));
    }
    let host = request.header("host").unwrap_or_default();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        return Some((403, error("unexpected Host header")));
    }
    if request.header("authorization") != Some(format!("Bearer {token}").as_str()) {
        return Some((401, error("missing or wrong token")));
    }
    if request.method != "GET" {
        return Some((405, error("only GET is allowed")));
    }
    None
}

async fn route(app: &AppHandle, request: &Request, token: &str, port: u16) -> (u16, String) {
    if let Some(refused) = refusal(request, token, port) {
        return refused;
    }
    let (path, query) = request.path.split_once('?').unwrap_or((request.path.as_str(), ""));
    match path {
        "/server-data" => server_data(app).await,
        "/market" => match market_filter(query) {
            Ok(filter) => market(app, &filter).await,
            Err(message) => (400, error(&message)),
        },
        _ => (404, error("not found")),
    }
}

/// The Market filter, built only from known values: nothing from the query reaches the page unchecked.
fn market_filter(query: &str) -> Result<serde_json::Value, String> {
    const KINDS: [&str; 2] = ["pokemon", "item"];
    const ORDERS: [&str; 3] = ["baratos", "caros", "recentes"];
    // Query name, game field, and whether decimals are allowed.
    const RANGES: [(&str, &str, bool); 10] = [
        ("minLevel", "nivelMin", false),
        ("maxLevel", "nivelMax", false),
        ("minPotential", "potenciaMin", false),
        ("maxPotential", "potenciaMax", false),
        ("minGrade", "notaMin", true),
        ("maxGrade", "notaMax", true),
        ("minBst", "bstMin", false),
        ("maxBst", "bstMax", false),
        ("minPrice", "precoMin", false),
        ("maxPrice", "precoMax", false),
    ];
    const CURRENCIES: [&str; 3] = ["", "gold", "orb"];
    const TYPES: [&str; 18] = [
        "NORMAL", "FIRE", "WATER", "GRASS", "ELECTRIC", "ICE", "FIGHTING", "POISON", "GROUND", "FLYING", "PSYCHIC",
        "BUG", "ROCK", "GHOST", "DRAGON", "DARK", "STEEL", "FAIRY",
    ];
    let mut filter = serde_json::json!({ "tipo": "pokemon", "ordem": "baratos", "moeda": "", "busca": "", "elementos": [], "pagina": 0, "soShiny": false });
    for (key, value) in tauri::Url::parse(&format!("http://bridge/?{query}")).map_err(|e| e.to_string())?.query_pairs() {
        let value = value.into_owned();
        match key.as_ref() {
            "kind" if KINDS.contains(&value.as_str()) => filter["tipo"] = value.into(),
            "order" if ORDERS.contains(&value.as_str()) => filter["ordem"] = value.into(),
            "currency" if CURRENCIES.contains(&value.as_str()) => filter["moeda"] = value.into(),
            "type" if TYPES.contains(&value.as_str()) => filter["elementos"] = serde_json::json!([value]),
            "search" if value.chars().count() <= 40 && value.chars().all(|c| c.is_alphanumeric() || " -.'".contains(c)) => {
                filter["busca"] = value.into()
            }
            "page" => match value.parse::<u32>() {
                // `page` starts at 1 for callers; the game counts from 0.
                Ok(page) if (1..=50).contains(&page) => filter["pagina"] = (page - 1).into(),
                _ => return Err(format!("invalid page: {value}")),
            },
            "shiny" if value == "true" || value == "false" => filter["soShiny"] = (value == "true").into(),
            name if RANGES.iter().any(|(query, _, _)| *query == name) => {
                let (_, field, decimal) = RANGES.iter().find(|(query, _, _)| *query == name).unwrap();
                let valid = !value.is_empty()
                    && value.len() <= 15
                    && value.chars().all(|c| c.is_ascii_digit() || (*decimal && c == '.'))
                    && value.parse::<f64>().is_ok();
                if !valid {
                    return Err(format!("invalid {name}: {value}"));
                }
                filter[*field] = value.into();
            }
            _ => return Err(format!("invalid parameter: {key}={value}")),
        }
    }
    Ok(filter)
}

/// One page of the Market, read through the first open account whose game is connected.
async fn market(app: &AppHandle, filter: &serde_json::Value) -> (u16, String) {
    let script = format!("return window.__deckMarket ? await window.__deckMarket.list({filter}) : null;");
    let mut last_error = String::from("no open account");
    for (label, webview) in app.webviews() {
        if crate::accounts::id_from_label(&label).is_none() {
            continue;
        }
        match crate::webkit::call_async(&webview, &script, Duration::from_secs(20)).await {
            Ok(json) if json != "null" => return (200, json),
            Ok(_) => {}
            Err(e) => last_error = e,
        }
    }
    (503, error(&format!("could not read the Market: {last_error}")))
}

/// The game rules from the first open account that has received them.
async fn server_data(app: &AppHandle) -> (u16, String) {
    for (label, webview) in app.webviews() {
        if crate::accounts::id_from_label(&label).is_none() {
            continue;
        }
        let script = "return window.__deckServerData ? window.__deckServerData.snapshot() : null;";
        if let Ok(json) = crate::webkit::call_async(&webview, script, Duration::from_secs(5)).await {
            if json != "null" {
                return (200, json);
            }
        }
    }
    (503, error("no open account has received the game rules yet; log in to the game in the deck"))
}

fn error(message: &str) -> String {
    serde_json::json!({ "error": message }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "abcdefghijklmnop1234";

    fn request(raw: &str) -> Request {
        parse_head(raw).expect("valid request head")
    }

    fn status(raw: &str) -> Option<u16> {
        refusal(&request(raw), TOKEN, 47615).map(|(status, _)| status)
    }

    #[test]
    fn accepts_a_get_from_the_local_mcp() {
        assert_eq!(status(&format!("GET /server-data HTTP/1.1\r\nHost: 127.0.0.1:47615\r\nAuthorization: Bearer {TOKEN}\r\n\r\n")), None);
    }

    #[test]
    fn refuses_web_pages_foreign_hosts_wrong_tokens_and_writes() {
        let ok = format!("Host: 127.0.0.1:47615\r\nAuthorization: Bearer {TOKEN}");
        assert_eq!(status(&format!("GET / HTTP/1.1\r\n{ok}\r\nOrigin: https://evil.test\r\n\r\n")), Some(403));
        assert_eq!(status(&format!("GET / HTTP/1.1\r\nHost: evil.test\r\nAuthorization: Bearer {TOKEN}\r\n\r\n")), Some(403));
        assert_eq!(status("GET / HTTP/1.1\r\nHost: 127.0.0.1:47615\r\nAuthorization: Bearer wrong\r\n\r\n"), Some(401));
        assert_eq!(status("GET / HTTP/1.1\r\nHost: 127.0.0.1:47615\r\n\r\n"), Some(401));
        assert_eq!(status(&format!("POST /server-data HTTP/1.1\r\n{ok}\r\n\r\n")), Some(405));
    }

    #[test]
    fn market_filter_only_takes_known_values() {
        let filter = market_filter("kind=pokemon&order=baratos&currency=gold&type=DRAGON&search=Mega Dragonite&page=2&shiny=true&minGrade=3.5&maxPrice=50000000").unwrap();
        assert_eq!(filter["notaMin"], "3.5");
        assert_eq!(filter["precoMax"], "50000000");
        assert_eq!(filter["elementos"], serde_json::json!(["DRAGON"]));
        assert_eq!(filter["busca"], "Mega Dragonite");
        assert_eq!(filter["pagina"], 1);
        assert_eq!(market_filter("").unwrap()["pagina"], 0);
        for bad in ["kind=buy", "order=x", "currency=usd", "type=LAVA", "search=a\"b", "page=0", "page=99", "shiny=1", "t=market.comprar", "minLevel=1.5", "maxPrice=-1", "minGrade=1e9", "minGrade="] {
            assert!(market_filter(bad).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn market_script_only_sends_the_listing_request() {
        let sent: Vec<&str> = MARKET_JS
            .match_indices("t: '")
            .map(|(i, _)| MARKET_JS[i + 4..].split('\'').next().unwrap_or_default())
            .collect();
        assert_eq!(sent, ["market.listar"]);
        for write in ["market.comprar", "market.criar", "market.cancelar", "shop.buy"] {
            assert!(!MARKET_JS.contains(write), "{write} must not appear");
        }
    }

    #[test]
    fn page_script_keeps_only_rule_fields() {
        for account_field in ["nick", "ouro", "gold", "itens", "equipe", "chat", "email", "token", "estado"] {
            assert!(!SERVER_DATA_JS.contains(&format!("'{account_field}'")), "{account_field} must not be kept");
        }
        assert!(SERVER_DATA_JS.contains("'tabelaTipos'"));
    }
}
