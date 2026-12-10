//! A extensão "Rotom Sniper" (compra no Mercado da Comunidade por regras, radar de shiny/P5/nota e o
//! painel do mercado, o "cockpit"). Como a /hunt, o deck faz o papel do navegador: baixa a versão
//! publicada na Chrome Web Store, guarda na pasta de dados e injeta nas contas. Diferente da /hunt, ela
//! usa `chrome.storage`, `chrome.tabs` e uma janela própria: o deck imita essas partes, com os dados e o
//! cockpit separados por conta. No Chrome o cockpit manda cada comando (inclusive "comprar esta oferta")
//! para todas as abas do jogo; aqui cada cockpit só fala com a própria conta.

use crate::deck::{self, Deck};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::HashMap,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager, Webview, WebviewUrl, WebviewWindowBuilder};
use uuid::Uuid;

const EXTENSION_ID: &str = "olccbpdjdkbfgondiiaicmlifhbcggmk";
const TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_JS: &str = include_str!("../scripts/rotom-page.js");
/// Os arquivos que o cockpit carrega, na ordem do `cockpit.html`.
const COCKPIT_FILES: [&str; 4] = ["qrcode.js", "items_db.js", "novidades.js", "cockpit.js"];

#[derive(Clone)]
struct Bundle {
    version: String,
    dir: PathBuf,
    manifest: Value,
    /// Os scripts da página do jogo, na ordem: a imitação do `chrome`, o motor e o content script.
    scripts: Vec<String>,
}

#[derive(Default)]
pub struct Rotom {
    bundle: Mutex<Option<Bundle>>,
    /// O `chrome.storage.local` de cada conta, em memória; o disco é gravado a cada mudança.
    stores: Mutex<HashMap<Uuid, Map<String, Value>>>,
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: String,
}

fn root(app: &AppHandle) -> PathBuf {
    deck::data_dir(app).join("extensions").join("rotom-sniper")
}

fn store_path(app: &AppHandle, id: Uuid) -> PathBuf {
    deck::data_dir(app).join("rotom").join(format!("{}.json", id.simple()))
}

pub fn cockpit_label(id: Uuid) -> String {
    format!("rotom-{}", id.simple())
}

/// A conta da página que chamou: a do jogo (`acc-…`) ou a do cockpit (`rotom-…`).
fn account_of(webview: &Webview) -> Option<Uuid> {
    let label = webview.label();
    crate::accounts::id_from_label(label).or_else(|| label.strip_prefix("rotom-").and_then(|s| Uuid::parse_str(s).ok()))
}

fn cockpit_account(webview: &Webview) -> Result<Uuid, String> {
    webview
        .label()
        .strip_prefix("rotom-")
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| "só o cockpit".to_owned())
}

pub fn load(app: &AppHandle) {
    let newest = std::fs::read_dir(root(app))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| read_bundle(&e.path()).ok())
        .max_by(|a, b| compare_versions(&a.version, &b.version));
    *app.state::<Rotom>().bundle.lock().unwrap() = newest;
}

fn read_file(dir: &Path, file: &str) -> Result<String, String> {
    let path = dir.join(file);
    if !path.starts_with(dir) || file.contains("..") {
        return Err(format!("caminho inválido: {file}"));
    }
    std::fs::read_to_string(&path).map_err(|e| format!("{file}: {e}"))
}

fn read_bundle(dir: &Path) -> Result<Bundle, String> {
    let text = read_file(dir, "manifest.json")?;
    let manifest: Manifest = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if !manifest.name.to_lowercase().contains("rotom") {
        return Err(format!("não é a Rotom Sniper: {}", manifest.name));
    }
    let raw: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let guard = |name: &str, body: String| {
        // Uma exceção não derruba o resto da página; fica em `__rotomErros` para saber onde foi.
        format!(
            "if (window.top === window) {{ try {{\n{body}\n}} catch (e) {{ (window.__rotomErros ||= []).push({} + ': ' + (e && e.stack || e)); console.error('[deck] Rotom Sniper', e); }} }}",
            serde_json::to_string(name).unwrap_or_default()
        )
    };
    let scripts = vec![
        PAGE_JS.replace("__ROTOM_MANIFEST__", &raw.to_string()),
        // O content script injeta estes dois por <script src>, o que a página não deixaria carregar daqui.
        // Entram já no início (o motor precisa pegar o WebSocket do jogo antes de ele abrir) e no mesmo
        // bloco: o motor usa a `const POKEIDLE_ITEMS_DB` do catálogo.
        guard("items_db.js + injected.js", format!("{}\n{}", read_file(dir, "items_db.js")?, read_file(dir, "injected.js")?)),
        guard(
            "content_script.js",
            format!("(function (chrome) {{\n{}\n}})(window.__rotomChrome);", read_file(dir, "content_script.js")?),
        ),
    ];
    read_file(dir, "cockpit.html")?;
    for file in COCKPIT_FILES {
        read_file(dir, file)?;
    }
    Ok(Bundle { version: manifest.version, dir: dir.to_owned(), manifest: raw, scripts })
}

fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a).cmp(&parts(b))
}

pub fn enabled(app: &AppHandle) -> bool {
    app.state::<Deck>().read(|c| c.rotom) && installed_version(app).is_some()
}

/// Os scripts a injetar numa conta nova: vazio com a extensão desligada ou ainda não baixada.
pub fn scripts(app: &AppHandle) -> Vec<String> {
    if !app.state::<Deck>().read(|c| c.rotom) {
        return Vec::new();
    }
    app.state::<Rotom>().bundle.lock().unwrap().as_ref().map(|b| b.scripts.clone()).unwrap_or_default()
}

pub fn installed_version(app: &AppHandle) -> Option<String> {
    app.state::<Rotom>().bundle.lock().unwrap().as_ref().map(|b| b.version.clone())
}

/// O zip de dentro do arquivo .crx da Chrome Web Store (o cabeçalho com as assinaturas vem antes).
fn crx_zip(bytes: &[u8]) -> Result<&[u8], String> {
    let word = |at: usize| -> Result<usize, String> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            .ok_or_else(|| "arquivo .crx cortado".to_owned())
    };
    if bytes.get(..4) != Some(b"Cr24") {
        return Err("não é um arquivo .crx".into());
    }
    let start = match word(4)? {
        3 => 12 + word(8)?,
        2 => 16 + word(8)? + word(12)?,
        v => return Err(format!("versão de .crx desconhecida: {v}")),
    };
    bytes.get(start..).ok_or_else(|| "arquivo .crx cortado".to_owned())
}

/// Baixa a versão publicada e fica com ela se for mais nova que a instalada. Devolve a versão em uso.
pub fn install(app: &AppHandle) -> Result<String, String> {
    let url = format!(
        "https://clients2.google.com/service/update2/crx?response=redirect&prodversion=131.0&acceptformat=crx2,crx3&x=id%3D{EXTENSION_ID}%26uc"
    );
    let mut bytes = Vec::new();
    crate::live_check::agent()
        .get(&url)
        .timeout(TIMEOUT)
        .call()
        .map_err(|e| e.to_string())?
        .into_reader()
        .take(20 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let staging = root(app).join(".baixando");
    let _ = std::fs::remove_dir_all(&staging);
    unzip(crx_zip(&bytes)?, &staging)?;
    let downloaded = read_bundle(&staging)?;
    if let Some(current) = installed_version(app) {
        if compare_versions(&current, &downloaded.version) != std::cmp::Ordering::Less {
            let _ = std::fs::remove_dir_all(&staging);
            return Ok(current);
        }
    }
    let target = root(app).join(&downloaded.version);
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target).map_err(|e| e.to_string())?;
    for old in std::fs::read_dir(root(app)).into_iter().flatten().flatten() {
        if old.path() != target {
            let _ = std::fs::remove_dir_all(old.path());
        }
    }
    let bundle = read_bundle(&target)?;
    let version = bundle.version.clone();
    *app.state::<Rotom>().bundle.lock().unwrap() = Some(bundle);
    Ok(version)
}

fn unzip(bytes: &[u8], into: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(name) = file.enclosed_name() else { continue };
        let path = into.join(name);
        if file.is_dir() {
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&path).map_err(|e| e.to_string())?;
        std::io::copy(&mut file, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Liga ou desliga. Ligar pela primeira vez baixa a extensão; as contas reabrem com ou sem ela.
pub fn set(app: &AppHandle, on: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if on {
            if let Err(err) = install(&app) {
                use tauri_plugin_dialog::DialogExt;
                app.dialog()
                    .message(format!("Não deu para baixar a extensão Rotom Sniper: {err}"))
                    .title("Rotom Sniper")
                    .show(|_| {});
                return;
            }
        }
        app.state::<Deck>().update(|c| c.rotom = on);
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if !on {
                for (label, window) in handle.webview_windows() {
                    if label.starts_with("rotom-") {
                        let _ = window.close();
                    }
                }
            }
            crate::accounts::respawn_all(&handle);
        });
    });
}

/// No início, com a extensão ligada: baixa a versão nova se saiu uma (vale a partir da próxima abertura).
pub fn update_later(app: &AppHandle) {
    if !app.state::<Deck>().read(|c| c.rotom) {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(err) = install(&app) {
            eprintln!("[rotom] não conferiu a versão nova: {err}");
        }
    });
}

/// O cockpit da conta, numa janela do deck (no Chrome, a janela que abre pelo ícone da extensão).
pub fn open_cockpit(app: &AppHandle, id: Uuid) {
    let label = cockpit_label(id);
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.unminimize();
        let _ = window.set_focus();
        return;
    }
    if !enabled(app) {
        return;
    }
    let Some(name) = app.state::<Deck>().accounts().into_iter().find(|a| a.id == id).map(|a| a.name) else {
        return;
    };
    deck::off_main(app, move |app| {
        let result = WebviewWindowBuilder::new(app, &label, WebviewUrl::App("rotom.html".into()))
            .title(format!("Rotom Sniper · {name}"))
            .inner_size(1160.0, 760.0)
            .min_inner_size(640.0, 400.0)
            .center()
            .build();
        if let Err(err) = result {
            eprintln!("[rotom] não abriu o cockpit de {name}: {err}");
        }
    });
}

// ---------- chrome.storage.local por conta ----------

fn with_store<T>(app: &AppHandle, id: Uuid, f: impl FnOnce(&mut Map<String, Value>) -> T) -> T {
    let rotom = app.state::<Rotom>();
    let mut stores = rotom.stores.lock().unwrap();
    let store = stores.entry(id).or_insert_with(|| {
        std::fs::read_to_string(store_path(app, id))
            .ok()
            .and_then(|t| serde_json::from_str::<Map<String, Value>>(&t).ok())
            .unwrap_or_default()
    });
    f(store)
}

fn save(app: &AppHandle, id: Uuid, store: &Map<String, Value>) {
    let path = store_path(app, id);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let temp = path.with_extension("json.tmp");
    let written = std::fs::write(&temp, Value::Object(store.clone()).to_string()).and_then(|()| std::fs::rename(&temp, &path));
    if let Err(err) = written {
        eprintln!("[rotom] não gravou os dados da conta: {err}");
    }
}

/// Aplica as mudanças e avisa a página do jogo e o cockpit da conta (o `chrome.storage.onChanged`).
fn change(app: &AppHandle, id: Uuid, updates: Vec<(String, Option<Value>)>) {
    let changes = with_store(app, id, |store| {
        let mut changes = Map::new();
        for (key, value) in updates {
            let old = match &value {
                Some(v) => store.insert(key.clone(), v.clone()),
                None => store.remove(&key),
            };
            if old.is_none() && value.is_none() {
                continue;
            }
            let mut change = Map::new();
            if let Some(old) = old {
                change.insert("oldValue".into(), old);
            }
            if let Some(new) = value {
                change.insert("newValue".into(), new);
            }
            changes.insert(key, Value::Object(change));
        }
        if !changes.is_empty() {
            save(app, id, store);
        }
        changes
    });
    if changes.is_empty() {
        return;
    }
    let changes = Value::Object(changes);
    if let Some(page) = app.get_webview(&crate::accounts::label(&id)) {
        let _ = page.eval(format!("window.__rotomChanged && window.__rotomChanged({changes})"));
    }
    let _ = app.emit_to(cockpit_label(id).as_str(), "rotom-changed", &changes);
}

#[tauri::command]
pub fn rotom_storage_get(app: AppHandle, webview: Webview, keys: Option<Vec<String>>) -> Result<Map<String, Value>, String> {
    let id = account_of(&webview).ok_or("página sem conta")?;
    Ok(with_store(&app, id, |store| match keys {
        None => store.clone(),
        Some(keys) => keys.into_iter().filter_map(|k| store.get(&k).cloned().map(|v| (k, v))).collect(),
    }))
}

#[tauri::command]
pub fn rotom_storage_set(app: AppHandle, webview: Webview, items: Map<String, Value>) -> Result<(), String> {
    let id = account_of(&webview).ok_or("página sem conta")?;
    change(&app, id, items.into_iter().map(|(k, v)| (k, Some(v))).collect());
    Ok(())
}

#[tauri::command]
pub fn rotom_storage_remove(app: AppHandle, webview: Webview, keys: Vec<String>) -> Result<(), String> {
    let id = account_of(&webview).ok_or("página sem conta")?;
    change(&app, id, keys.into_iter().map(|k| (k, None)).collect());
    Ok(())
}

// ---------- O cockpit ----------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cockpit {
    html: String,
    scripts: HashMap<String, String>,
    manifest: Value,
}

#[tauri::command]
pub fn rotom_cockpit(app: AppHandle, webview: Webview) -> Result<Cockpit, String> {
    cockpit_account(&webview)?;
    let bundle = app.state::<Rotom>().bundle.lock().unwrap().clone().ok_or("a extensão não está instalada")?;
    let mut scripts = HashMap::new();
    for file in COCKPIT_FILES {
        scripts.insert(file.to_owned(), read_file(&bundle.dir, file)?);
    }
    Ok(Cockpit { html: read_file(&bundle.dir, "cockpit.html")?, scripts, manifest: bundle.manifest })
}

/// O `chrome.tabs.query` do cockpit: a página do jogo da conta, se estiver aberta.
#[tauri::command]
pub fn rotom_game_open(app: AppHandle, webview: Webview) -> Result<bool, String> {
    let id = cockpit_account(&webview)?;
    let open = app
        .get_webview(&crate::accounts::label(&id))
        .and_then(|page| page.url().ok())
        .is_some_and(|url| url.host_str() == Some("pokeidle.io"));
    Ok(open)
}

/// O `chrome.tabs.sendMessage` do cockpit: entrega o comando ao content script da própria conta.
#[tauri::command]
pub fn rotom_send(app: AppHandle, webview: Webview, message: Value) -> Result<(), String> {
    let id = cockpit_account(&webview)?;
    let page = app.get_webview(&crate::accounts::label(&id)).ok_or("a conta está desligada")?;
    page.eval(format!("window.__rotomDeliver && window.__rotomDeliver({message})")).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{compare_versions, crx_zip};
    use std::cmp::Ordering;

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(compare_versions("1.5.10", "1.5.9"), Ordering::Greater);
        assert_eq!(compare_versions("1.5.10", "1.5.10"), Ordering::Equal);
    }

    #[test]
    fn crx3_skips_the_header() {
        let mut crx = b"Cr24".to_vec();
        crx.extend(3u32.to_le_bytes());
        crx.extend(2u32.to_le_bytes());
        crx.extend([0xAA, 0xBB]);
        crx.extend(b"PK");
        assert_eq!(crx_zip(&crx).unwrap(), b"PK");
        assert!(crx_zip(b"PK\x03\x04").is_err());
    }
}
