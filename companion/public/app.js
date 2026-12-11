import {
  aleatorio,
  b64uDecode,
  b64uEncode,
  gerarChaves,
  exportarPublica,
  prova,
  derivarSessao,
  cifrar,
  decifrar,
} from "./crypto.js";

const SALA_RE = /^[A-Za-z0-9_-]{22}$/;
const MAX_EVENTOS = 80;
const ALERTAS_BOOL = ["shiny", "semItens", "morte", "venda", "leilao", "caiu", "pvp"];
const $ = (id) => document.getElementById(id);

const fmtInt = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 0 });
const fmtCompacto = new Intl.NumberFormat("pt-BR", { notation: "compact", maximumFractionDigits: 1 });
const fmtNota = new Intl.NumberFormat("pt-BR", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const fmtPct = new Intl.NumberFormat("pt-BR", { maximumFractionDigits: 1 });
const fmtData = new Intl.DateTimeFormat("pt-BR", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });

// ---------- IndexedDB ----------

function abrirDb() {
  return new Promise((ok, falha) => {
    const req = indexedDB.open("pokeidle-companion", 1);
    req.onupgradeneeded = () => req.result.createObjectStore("kv");
    req.onsuccess = () => ok(req.result);
    req.onerror = () => falha(req.error);
  });
}

const dbPronto = abrirDb();

async function kv(modo, fn) {
  const db = await dbPronto;
  return new Promise((ok, falha) => {
    const tx = db.transaction("kv", modo);
    const req = fn(tx.objectStore("kv"));
    tx.oncomplete = () => ok(req?.result);
    tx.onerror = () => falha(tx.error);
  });
}

const dbGet = (k) => kv("readonly", (s) => s.get(k));
const dbSet = (k, v) => kv("readwrite", (s) => s.put(v, k));
const dbLimpar = () => kv("readwrite", (s) => s.clear());

// ---------- estado ----------

const st = {
  chaves: null,
  pubCel: null,
  pareamento: null, // { sala, pubDeck, p?, confirmado }
  ws: null,
  tentativas: 0,
  timerReconexao: null,
  relayOn: false,
  deckOn: false,
  sessao: null, // { chave, seqOut, seqIn }
  nCelular: null,
  helloEm: 0,
  config: null,
  contas: null,
  eventos: [],
  recusado: null,
  aba: "contas",
  filtro: "tudo",
  abertas: new Set(),
  novos: 0,
};

// ---------- pareamento ----------

function lerLinkPareamento(texto) {
  let hash = String(texto || "").trim();
  const i = hash.indexOf("#");
  if (i >= 0) hash = hash.slice(i + 1);
  const q = new URLSearchParams(hash);
  if (q.get("v") !== "1") return null;
  const sala = q.get("r");
  const pubDeck = q.get("k");
  const p = q.get("p");
  try {
    if (!SALA_RE.test(sala || "")) return null;
    const k = b64uDecode(pubDeck || "");
    if (k.length !== 65 || k[0] !== 0x04) return null;
    if (b64uDecode(p || "").length !== 16) return null;
  } catch {
    return null;
  }
  return { sala, pubDeck, p };
}

async function parear(link) {
  const anterior = st.pareamento;
  const mesmoDeck = anterior && anterior.sala === link.sala && anterior.pubDeck === link.pubDeck;
  st.pareamento = { sala: link.sala, pubDeck: link.pubDeck, p: link.p, confirmado: mesmoDeck && anterior.confirmado };
  st.recusado = null;
  await dbSet("pareamento", st.pareamento);
  if (!mesmoDeck) {
    st.config = null;
    st.contas = null;
    st.eventos = [];
    st.abertas.clear();
  }
  pararCamera();
  mostrarTela();
  desconectar();
  conectar();
}

// ---------- relay ----------

function urlRelay() {
  const proto = location.protocol === "https:" ? "wss" : "ws";
  return `${proto}://${location.host}/relay/${st.pareamento.sala}?role=phone`;
}

function conectar() {
  if (!st.pareamento || st.ws) return;
  clearTimeout(st.timerReconexao);
  const ws = new WebSocket(urlRelay());
  st.ws = ws;
  ws.onopen = () => {
    st.tentativas = 0;
    st.relayOn = true;
    render();
  };
  ws.onmessage = (e) => {
    if (st.ws !== ws) return;
    let quadro;
    try {
      quadro = JSON.parse(e.data);
    } catch {
      return;
    }
    // Em fila: o hello deriva a chave (assíncrono) e as mensagens que o deck manda logo atrás precisam dela.
    st.fila = (st.fila ?? Promise.resolve())
      .then(() => (st.ws === ws ? tratarQuadro(quadro) : null))
      .catch((erro) => console.warn("quadro", erro));
  };
  ws.onclose = () => {
    if (st.ws !== ws) return;
    st.ws = null;
    st.relayOn = false;
    st.deckOn = false;
    st.sessao = null;
    render();
    agendarReconexao();
  };
}

function desconectar() {
  clearTimeout(st.timerReconexao);
  const ws = st.ws;
  st.ws = null;
  st.relayOn = false;
  st.deckOn = false;
  st.sessao = null;
  ws?.close();
}

function agendarReconexao() {
  if (!st.pareamento) return;
  clearTimeout(st.timerReconexao);
  const base = Math.min(30000, 1000 * 2 ** st.tentativas);
  st.tentativas = Math.min(st.tentativas + 1, 5);
  st.timerReconexao = setTimeout(conectar, base / 2 + Math.random() * (base / 2));
}

function reconectarAgora() {
  if (!st.pareamento || st.ws) return;
  st.tentativas = 0;
  conectar();
}

function enviarQuadro(obj) {
  if (st.ws?.readyState === WebSocket.OPEN) st.ws.send(JSON.stringify(obj));
}

async function enviarHello() {
  st.sessao = null;
  st.nCelular = aleatorio(16);
  st.helloEm = Date.now();
  const hello = { t: "hello", v: 1, pub: st.pubCel, n: st.nCelular, nome: nomeAparelho() };
  if (st.pareamento.p) hello.proof = await prova(st.pareamento.p, b64uDecode(st.pubCel));
  enviarQuadro(hello);
  render();
}

async function enviar(msg) {
  const s = st.sessao;
  if (!s) return false;
  s.seqOut += 1;
  const c = await cifrar(s.chave, { ...msg, seq: s.seqOut }, "p2d");
  enviarQuadro({ t: "msg", c });
  return true;
}

async function tratarQuadro(q) {
  if (q.ev === "deck-on") {
    st.deckOn = true;
    render();
    return enviarHello();
  }
  if (q.ev === "deck-off") {
    st.deckOn = false;
    st.sessao = null;
    return render();
  }
  if (!q.d || typeof q.d !== "object") return;
  const d = q.d;

  if (d.t === "hello") {
    const nCelular = st.nCelular;
    const chave = await derivarSessao({
      privada: st.chaves.privateKey,
      pubDeck: st.pareamento.pubDeck,
      sala: st.pareamento.sala,
      nDeck: d.n,
      nCelular,
    });
    if (nCelular !== st.nCelular) return;
    st.sessao = { chave, seqOut: 0, seqIn: 0 };
    st.recusado = null;
    if (st.pareamento.p || !st.pareamento.confirmado) {
      st.pareamento = { sala: st.pareamento.sala, pubDeck: st.pareamento.pubDeck, confirmado: true };
      await dbSet("pareamento", st.pareamento);
    }
    return render();
  }

  if (d.t === "recusado") {
    const motivo = d.motivo || "sem motivo";
    // Já pareado e recusado: o deck não conhece mais este aparelho (despareou por lá). Volta ao zero.
    if (st.pareamento.confirmado) {
      await apagarTudo();
      return mostrarErro("erro-link", `O deck desfez o pareamento (${motivo}). Para usar de novo, escaneie o QR do deck.`);
    }
    await esquecerPareamento();
    return mostrarErro("erro-link", `O deck recusou o pareamento (${motivo}). Abra o pareamento no deck e escaneie o QR de novo.`);
  }

  if (d.t === "msg" && st.sessao) {
    const s = st.sessao;
    let m;
    try {
      m = await decifrar(s.chave, d.c, "d2p");
    } catch {
      // Dois hellos cruzados (deck-on repetido) deixam a chave de um lado diferente da do outro.
      if (Date.now() - st.helloEm > 3000) enviarHello();
      return;
    }
    if (st.sessao !== s || typeof m.seq !== "number" || m.seq <= s.seqIn) return;
    s.seqIn = m.seq;
    tratarMensagem(m);
  }
}

function tratarMensagem(m) {
  switch (m.t) {
    case "config":
      st.config = { vapid: m.vapid, alertas: m.alertas || {}, push: !!m.push };
      sincronizarPush();
      renderAlertas();
      renderPush();
      renderFeed();
      return;
    case "estado":
      st.contas = Array.isArray(m.contas) ? m.contas : [];
      renderContas();
      renderResumo();
      return;
    case "eventos":
      st.eventos = (Array.isArray(m.lista) ? m.lista : []).slice().sort((a, b) => (b.em || 0) - (a.em || 0));
      st.eventos.length = Math.min(st.eventos.length, MAX_EVENTOS);
      renderFeed();
      return;
    case "evento": {
      const { t, seq, ...ev } = m;
      if (ev.id != null && st.eventos.some((e) => e.id === ev.id)) return;
      st.eventos.unshift(ev);
      st.eventos.length = Math.min(st.eventos.length, MAX_EVENTOS);
      if (st.aba !== "atividade") st.novos += 1;
      renderFeed();
      return;
    }
  }
}

// ---------- push ----------

const ehIos = /iPad|iPhone|iPod/.test(navigator.userAgent) || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const ehStandalone = () => navigator.standalone === true || matchMedia("(display-mode: standalone)").matches;
const suportaPush = () => "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;

function nomeAparelho() {
  const ua = navigator.userAgent;
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua) || (ehIos && !/iPhone|iPod/.test(ua))) return "iPad";
  if (/Android/.test(ua)) return "Android";
  return "Navegador";
}

async function assinaturaLocal() {
  if (!suportaPush()) return null;
  const reg = await navigator.serviceWorker.ready;
  return reg.pushManager.getSubscription();
}

function mesmaChave(sub, vapid) {
  const atual = sub?.options?.applicationServerKey;
  return !!atual && b64uEncode(atual) === vapid;
}

function paraDeck(sub) {
  const j = sub.toJSON();
  return { endpoint: j.endpoint, keys: { p256dh: j.keys.p256dh, auth: j.keys.auth } };
}

async function ativarPush() {
  esconderErro("erro-push");
  if (!st.config?.vapid || !st.sessao) return mostrarErro("erro-push", "O deck precisa estar online.");
  const permissao = await Notification.requestPermission();
  if (permissao !== "granted") {
    render();
    return mostrarErro("erro-push", "Permissão negada. Libere as notificações do PokeIdle Deck nos ajustes do aparelho.");
  }
  const reg = await navigator.serviceWorker.ready;
  let sub = await reg.pushManager.getSubscription();
  if (sub && !mesmaChave(sub, st.config.vapid)) {
    await sub.unsubscribe();
    sub = null;
  }
  sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: b64uDecode(st.config.vapid) });
  await enviar({ t: "push", sub: paraDeck(sub) });
}

async function desativarPush() {
  esconderErro("erro-push");
  const sub = await assinaturaLocal();
  await sub?.unsubscribe();
  await enviar({ t: "push", sub: null });
}

// O deck apaga assinaturas que o serviço de push deu como mortas (404/410); se este aparelho ainda tem uma válida, reenviamos.
async function sincronizarPush() {
  if (!st.config || st.config.push || !suportaPush() || Notification.permission !== "granted") return;
  const sub = await assinaturaLocal();
  if (sub && mesmaChave(sub, st.config.vapid)) enviar({ t: "push", sub: paraDeck(sub) });
}

// ---------- alertas ----------

let timerAlertas = null;

function enviarAlertas() {
  clearTimeout(timerAlertas);
  timerAlertas = setTimeout(() => {
    const ligada = $("alerta-nota-ligada").checked;
    let nota = Number.parseFloat(String($("alerta-nota").value).replace(",", "."));
    if (!Number.isFinite(nota)) nota = 0;
    nota = Math.round(Math.min(10, Math.max(0, nota)) * 10) / 10;
    const alertas = { ...st.config?.alertas, notaMin: ligada ? nota : null };
    for (const k of ALERTAS_BOOL) alertas[k] = $(`alerta-${k}`).checked;
    if (st.config) st.config.alertas = alertas;
    enviar({ t: "alertas", ...alertas });
  }, 400);
}

// ---------- câmera / QR ----------

let camera = null;

function carregarJsQR() {
  if (window.jsQR) return Promise.resolve(window.jsQR);
  return new Promise((ok, falha) => {
    const s = document.createElement("script");
    s.src = "/vendor/jsQR.js";
    s.onload = () => ok(window.jsQR);
    s.onerror = () => falha(new Error("não foi possível carregar o leitor de QR"));
    document.head.append(s);
  });
}

async function escanear() {
  esconderErro("erro-camera");
  if (!navigator.mediaDevices?.getUserMedia) {
    return mostrarErro("erro-camera", "Este navegador não dá acesso à câmera. Cole o link de pareamento abaixo.");
  }
  let jsQR, stream;
  try {
    [jsQR, stream] = await Promise.all([
      carregarJsQR(),
      navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" }, audio: false }),
    ]);
  } catch (erro) {
    return mostrarErro("erro-camera", `Não foi possível abrir a câmera: ${erro.message || erro}`);
  }
  const video = $("video");
  video.srcObject = stream;
  await video.play().catch(() => {});
  $("camera").classList.remove("hidden");
  $("btn-escanear").classList.add("hidden");
  const canvas = document.createElement("canvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  camera = { stream, raf: 0 };

  const quadro = () => {
    if (!camera) return;
    if (video.readyState >= 2 && video.videoWidth) {
      const escala = Math.min(1, 640 / Math.max(video.videoWidth, video.videoHeight));
      canvas.width = Math.round(video.videoWidth * escala);
      canvas.height = Math.round(video.videoHeight * escala);
      ctx.drawImage(video, 0, 0, canvas.width, canvas.height);
      const img = ctx.getImageData(0, 0, canvas.width, canvas.height);
      const qr = jsQR(img.data, img.width, img.height, { inversionAttempts: "attemptBoth" });
      if (qr?.data) {
        const link = lerLinkPareamento(qr.data);
        if (link) return void parear(link);
        mostrarErro("erro-camera", "Esse QR não é de pareamento do PokeIdle Deck.");
      }
    }
    camera.raf = requestAnimationFrame(quadro);
  };
  camera.raf = requestAnimationFrame(quadro);
}

function pararCamera() {
  if (camera) {
    cancelAnimationFrame(camera.raf);
    for (const t of camera.stream.getTracks()) t.stop();
    camera = null;
  }
  $("video").srcObject = null;
  $("camera").classList.add("hidden");
  $("btn-escanear").classList.remove("hidden");
}

// ---------- UI ----------

const ABAS = ["contas", "atividade", "alertas"];
const LOCAIS = { hunt: "Hunt", centro: "No centro", safari: "Safari", torre: "Torre", boss: "Boss" };
const AVISOS = new Set(["semItens", "morte", "caiu", "leilao"]);
const BONS = new Set(["venda", "nivel", "evolucao", "boss", "voltou"]);
const ICONES = {
  captura: "🎯",
  semItens: "🎒",
  morte: "💀",
  venda: "💰",
  leilao: "🔨",
  nivel: "⬆️",
  evolucao: "🧬",
  boss: "🏆",
  caiu: "🔌",
  voltou: "✅",
  pvp: "⚔️",
};
const CHEVRON =
  '<svg class="chevron" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg>';

function mostrarErro(id, texto) {
  const e = $(id);
  e.textContent = texto;
  e.classList.remove("hidden");
}

function esconderErro(id) {
  $(id).classList.add("hidden");
}

function el(tag, classe, texto) {
  const e = document.createElement(tag);
  if (classe) e.className = classe;
  if (texto != null) e.textContent = texto;
  return e;
}

const ehNum = (v) => typeof v === "number" && Number.isFinite(v);

function fmtNum(v) {
  if (!ehNum(v)) return "—";
  return Math.abs(v) >= 100000 ? fmtCompacto.format(v) : fmtInt.format(v);
}

function ha(em, agora = Date.now()) {
  const min = Math.floor(Math.max(0, agora - em) / 60000);
  if (min < 1) return "agora";
  if (min < 60) return `há ${min} min`;
  const h = Math.floor(min / 60);
  if (h < 24) return `há ${h} h`;
  const d = Math.floor(h / 24);
  if (d < 7) return d === 1 ? "ontem" : `há ${d} dias`;
  return fmtData.format(new Date(em));
}

function duracao(ms) {
  const min = Math.floor(Math.max(0, ms) / 60000);
  if (min < 1) return "menos de 1 min";
  if (min < 60) return `${min} min`;
  const h = Math.floor(min / 60);
  if (h < 24) return min % 60 ? `${h} h ${min % 60} min` : `${h} h`;
  const d = Math.floor(h / 24);
  return h % 24 ? `${d} d ${h % 24} h` : `${d} d`;
}

function textoTempo(fmt, em) {
  return fmt === "dur" ? duracao(Date.now() - em) : ha(em);
}

// Spans com data-em são reescritos pelo relógio de 30 s sem refazer as listas.
function tempo(em, fmt = "ha") {
  const s = el("span", null, textoTempo(fmt, em));
  s.dataset.em = String(em);
  s.dataset.fmt = fmt;
  return s;
}

function atualizarTempos() {
  for (const s of document.querySelectorAll("[data-em]")) {
    const texto = textoTempo(s.dataset.fmt, Number(s.dataset.em));
    if (s.textContent !== texto) s.textContent = texto;
  }
}

function juntar(destino, partes, sep = " · ") {
  partes.filter((p) => p != null && p !== "").forEach((p, i) => {
    if (i) destino.append(sep);
    destino.append(p);
  });
  return destino;
}

function mostrarTela() {
  const pareado = !!st.pareamento;
  $("tela-parear").classList.toggle("hidden", pareado);
  $("tela-app").classList.toggle("hidden", !pareado);
  $("abas").classList.toggle("hidden", !pareado);
  document.body.classList.toggle("sem-abas", !pareado);
  render();
}

function trocarAba(aba) {
  if (!ABAS.includes(aba)) return;
  const mudou = st.aba !== aba;
  st.aba = aba;
  try {
    localStorage.setItem("aba", aba);
  } catch {}
  if (aba === "atividade") st.novos = 0;
  aplicarAba();
  if (mudou) scrollTo(0, 0);
}

function aplicarAba() {
  for (const a of ABAS) $(`aba-${a}`).classList.toggle("hidden", a !== st.aba);
  for (const b of document.querySelectorAll("nav.abas .aba")) b.setAttribute("aria-selected", String(b.dataset.aba === st.aba));
  const badge = $("badge-atividade");
  badge.classList.toggle("hidden", !st.novos);
  badge.textContent = st.novos > 9 ? "9+" : String(st.novos);
}

function renderStatus() {
  const s = $("status");
  let texto, cor;
  if (!st.pareamento) [texto, cor] = ["Não pareado", "off"];
  else if (st.recusado) [texto, cor] = ["Recusado", "err"];
  else if (!st.relayOn) [texto, cor] = [navigator.onLine ? "Conectando…" : "Sem internet", "wait"];
  else if (!st.deckOn) [texto, cor] = ["Deck offline", "off"];
  else if (!st.sessao) [texto, cor] = ["Falando com o deck…", "wait"];
  else [texto, cor] = ["Deck online", "on"];
  s.textContent = texto;
  s.dataset.s = cor;
}

function situacao(c) {
  if (c.off) return { dot: "", st: "", rotulo: "Desligada", aviso: "Conta desligada no deck.", avisoCls: "off", problema: true };
  if (c.login) {
    return { dot: "warn", st: "st-warn", rotulo: "Na tela de login", aviso: "Parada na tela de login. Entre pelo deck para voltar a jogar.", avisoCls: "warn", problema: true };
  }
  if (!c.conectada) return { dot: "danger", st: "st-danger", rotulo: "Desconectada", aviso: "Sem conexão com o jogo.", avisoCls: "", problema: true };
  return { dot: "ok", st: "st-ok", rotulo: "Jogando", aviso: null, problema: false };
}

function textoLocal(l) {
  if (!l) return null;
  const tipo = LOCAIS[l.tipo];
  if (tipo && l.nome) return `${tipo} · ${l.nome}`;
  return tipo || l.nome || null;
}

function renderResumo() {
  const r = $("resumo");
  const contas = st.contas;
  r.classList.toggle("hidden", !st.pareamento || !contas?.length);
  if (!contas?.length) return r.replaceChildren();
  let ouroHora = 0;
  let capturas = 0;
  let jogando = 0;
  let problema = 0;
  for (const c of contas) {
    if (ehNum(c.sessao?.ouroHora)) ouroHora += c.sessao.ouroHora;
    if (ehNum(c.sessao?.capturas)) capturas += c.sessao.capturas;
    if (situacao(c).problema) problema += 1;
    else jogando += 1;
  }
  const item = (valor, rotulo, cls) => {
    const s = el("span", cls);
    s.append(el("b", "num", valor), ` ${rotulo}`);
    return s;
  };
  const itens = [
    item(fmtNum(ouroHora), "ouro/h"),
    item(fmtNum(capturas), capturas === 1 ? "captura" : "capturas"),
    item(String(jogando), "jogando"),
  ];
  if (problema) itens.push(item(String(problema), "com problema", "ruim"));
  r.replaceChildren(...itens);
  r.style.opacity = st.sessao ? "" : "0.55";
}

function metrica(rotulo, valor, cls) {
  const d = el("div", "metrica");
  d.append(el("span", null, rotulo), el("b", cls, valor));
  return d;
}

function celula(rotulo, valor, cls) {
  const d = el("div");
  d.append(el("span", null, rotulo), el("b", cls, valor));
  return d;
}

function barra(pct, cls) {
  const b = el("div", "barra");
  const i = el("i", cls);
  i.style.width = `${Math.max(0, Math.min(100, pct))}%`;
  b.append(i);
  return b;
}

function bloco(titulo, extra) {
  const b = el("div", "bloco");
  const h = el("h3", null, titulo);
  if (extra) h.append(extra);
  b.append(h);
  return b;
}

function itemTime(p) {
  const li = el("li", `poke${p.ativo ? " ativo" : ""}`);
  const nome = el("div", "poke-nome");
  if (p.shiny) nome.append(el("span", "sh", "✦"));
  nome.append(p.nome || "?");
  if (p.ativo) nome.append(el("span", "campo", "em campo"));
  li.append(nome, el("div", "poke-nv", ehNum(p.nivel) ? `nv ${fmtInt.format(p.nivel)}` : ""));
  if (ehNum(p.hp) && ehNum(p.maxHp) && p.maxHp > 0) {
    const pct = (p.hp / p.maxHp) * 100;
    li.append(barra(pct, pct < 20 ? "baixo" : pct < 50 ? "meio" : ""), el("div", "poke-hp", `${fmtNum(p.hp)}/${fmtNum(p.maxHp)}`));
  }
  return li;
}

const DROP_CURTO = {
  "Boss Token": "Boss Token",
  "Key Fragment": "Frag. de chave",
  "Shiny Stone Fragment": "Frag. Shiny Stone",
  "Bicycle Fragment": "Frag. de bicicleta",
  "Sacrifice Bone": "Sacrifice Bone",
  "Shiny Egg Fragment": "Frag. ovo shiny",
};

/** Resumo de uma linha dos achados da sessão do jogo, para o cartão fechado. */
function faixaAchados(a) {
  if (!a) return null;
  const f = el("div", "achados");
  if (a.shinies) {
    const tem = a.shinies.vistos > 0 || a.shinies.capturados > 0;
    f.classList.toggle("tem", tem);
    f.append(el("span", "ach-ic", "✨"), el("b", "num", fmtInt.format(a.shinies.vistos)), " vistos · ",
      el("b", "num", fmtInt.format(a.shinies.capturados)), " capturados");
  }
  const drops = (a.drops ?? []).filter((x) => !a.shinies || x.qtd > 0);
  for (const x of drops) {
    const p = el("span", `ach-drop${x.qtd > 0 ? " tem" : ""}`);
    p.append(el("b", "num", fmtInt.format(x.qtd)), ` ${DROP_CURTO[x.nome] ?? x.nome}`);
    f.append(p);
  }
  if (!f.childElementCount) return null;
  const onde = el("span", "ach-onde", "na sessão");
  f.append(onde);
  return f;
}

const TIERS = {
  bronze: "Bronze", prata: "Prata", ouro: "Ouro", platina: "Platina", diamante: "Diamante",
  mestre: "Mestre", graomestre: "Grão-Mestre", challenger: "Challenger",
};

function textoRank(p) {
  if (!p.tier) return null;
  return [TIERS[p.tier.id] ?? p.tier.id, p.tier.divisao].filter(Boolean).join(" ");
}

const sinal = (n) => (n > 0 ? `+${fmtInt.format(n)}` : n < 0 ? `−${fmtInt.format(-n)}` : "0");

/** PvP no cartão fechado, como um placar: rank à esquerda, sessão à direita. */
function faixaPvp(p) {
  if (!p) return null;
  const s = p.sessao ?? { vitorias: 0, derrotas: 0, pontos: 0 };
  const jogou = s.vitorias + s.derrotas > 0;
  const f = el("div", "pvp-faixa");
  f.append(el("span", "pvp-ic", "⚔️"));

  const esq = el("div", "pvp-col");
  esq.append(el("b", "pvp-rank", textoRank(p) ?? "PvP"));
  const fila = p.naFila ? "na fila" : p.autoFila ? "auto-fila" : null;
  esq.append(el("span", "pvp-sub", [ehNum(p.pontos) ? `${fmtInt.format(p.pontos)} pts` : null, fila].filter(Boolean).join(" · ")));
  f.append(esq);

  const dir = el("div", "pvp-col pvp-placar");
  if (jogou) {
    const placar = el("b", "pvp-score num");
    placar.append(el("span", "v", String(s.vitorias)), el("span", "sep", "–"), el("span", "d", String(s.derrotas)));
    dir.append(placar, el("span", `pvp-sub num ${s.pontos > 0 ? "v" : s.pontos < 0 ? "d" : ""}`, `${sinal(s.pontos)} pts`));
  } else {
    dir.append(el("b", "pvp-score vazio", "—"), el("span", "pvp-sub", "sem partidas"));
  }
  f.append(dir);
  return f;
}

function blocoPvp(p) {
  const b = bloco("PvP", el("small", null, p.autoFila ? "auto-fila ligado" : "auto-fila desligado"));
  const s = p.sessao ?? { vitorias: 0, derrotas: 0, pontos: 0 };
  const g = el("div", "grade");
  const total = ehNum(p.vitorias) && ehNum(p.derrotas) ? p.vitorias + p.derrotas : null;
  g.append(
    celula("Rank", textoRank(p) ?? "—"),
    celula("Pontos", fmtNum(p.pontos)),
    celula("Posição", ehNum(p.posicao) ? `${fmtInt.format(p.posicao)}º` : "—"),
    celula("Sessão", `${s.vitorias}V ${s.derrotas}D`, s.vitorias + s.derrotas ? (s.vitorias >= s.derrotas ? "bom" : "ruim") : null),
    celula("Saldo", sinal(s.pontos), s.pontos > 0 ? "bom" : s.pontos < 0 ? "ruim" : null),
    celula("Total V/D", total == null ? "—" : `${fmtInt.format(p.vitorias)}/${fmtInt.format(p.derrotas)}`),
  );
  b.append(g);
  if (p.partidas?.length) {
    const ul = el("ul", "pvp-partidas");
    for (const x of p.partidas) {
      const li = el("li", x.venci ? "v" : "d");
      const rival = typeof x.oponente === "object" ? x.oponente?.nick ?? "?" : x.oponente;
      li.append(el("span", "pvp-res", x.venci ? "V" : "D"), el("span", "pvp-op", rival + (x.amistoso ? " · amistoso" : "")));
      const dir = el("span", "pvp-dir");
      dir.append(el("b", "num", sinal(x.delta)), " ", tempo(x.em));
      li.append(dir);
      ul.append(li);
    }
    b.append(ul);
  }
  return b;
}

function detalheConta(c) {
  const d = el("div", "conta-detalhe");

  if (c.pvp) d.append(blocoPvp(c.pvp));

  const a = c.achados;
  if (a && (a.shinies || a.drops?.length)) {
    const desde = ehNum(a.desde) ? el("small", null, "desde ") : null;
    desde?.append(tempo(a.desde));
    const b = bloco(a.lugar === "outland" ? "Drops da sessão" : "Achados da sessão", desde);
    const g = el("div", "grade");
    if (a.shinies) {
      g.append(
        celula("Shinies vistos", fmtNum(a.shinies.vistos), a.shinies.vistos > 0 ? "bom" : null),
        celula("Shinies capturados", fmtNum(a.shinies.capturados), a.shinies.capturados > 0 ? "bom" : null),
      );
    }
    for (const x of a.drops ?? []) g.append(celula(DROP_CURTO[x.nome] ?? x.nome, fmtNum(x.qtd), x.qtd > 0 ? "bom" : null));
    b.append(g);
    d.append(b);
  }

  if (Array.isArray(c.time) && c.time.length) {
    const b = bloco("Time");
    const ul = el("ul", "time");
    ul.append(...c.time.map(itemTime));
    b.append(ul);
    d.append(b);
  }

  const s = c.sessao;
  if (s) {
    const desde = ehNum(s.desde) ? el("small", null, "começou ") : null;
    desde?.append(tempo(s.desde));
    const b = bloco("Sessão", desde);
    const g = el("div", "grade");
    g.append(
      celula("Abates", fmtNum(s.abates)),
      celula("Capturas", fmtNum(s.capturas)),
      celula("Shinies", fmtNum(s.shinies), s.shinies > 0 ? "bom" : null),
      celula("Fugas", fmtNum(s.fugas)),
      celula("Mortes", fmtNum(s.mortes), s.mortes > 0 ? "ruim" : null),
      celula("Abates/h", fmtNum(s.abatesHora)),
      celula("Ouro ganho", fmtNum(s.ouro)),
      celula("XP ganho", fmtNum(s.xp)),
      celula("Capturas/h", fmtNum(s.capturasHora)),
    );
    b.append(g);
    d.append(b);
  }

  const e = c.estoque;
  if (e) {
    let recompra;
    if (!e.recompra) recompra = el("small", "estoque-st", "recompra desligada");
    else if (e.pausada) recompra = el("small", "estoque-st warn", "recompra pausada");
    else recompra = el("small", "estoque-st ok", "recompra ligada");
    const b = bloco("Estoque", recompra);
    const g = el("div", "grade");
    g.append(celula("Bolas", fmtNum(e.bolas)), celula("Poções", fmtNum(e.pocoes)), celula("Revives", fmtNum(e.revives)));
    b.append(g);
    d.append(b);
  }

  if (c.lives) {
    const b = bloco("Lives");
    b.append(el("div", "lives", c.lives));
    d.append(b);
  }

  if (ehNum(c.rodandoDesde) && !c.off) {
    const r = el("div", "rodando", "Rodando há ");
    r.append(tempo(c.rodandoDesde, "dur"));
    d.append(r);
  }

  if (!d.childElementCount) d.append(el("p", "vazio", c.off ? "Sem dados com a conta desligada." : "O jogo ainda não mandou detalhes."));
  return d;
}

function cardConta(c) {
  const sit = situacao(c);
  const aberta = st.abertas.has(c.id);
  const card = el("article", `conta${sit.problema && !c.off ? " problema" : ""}${c.login ? " login" : ""}${aberta ? " aberta" : ""}`);
  card.dataset.id = c.id;

  const cab = el("button", "conta-cab");
  cab.type = "button";
  cab.setAttribute("aria-expanded", String(aberta));

  const l1 = el("div", "conta-linha1");
  l1.append(el("span", `dot ${sit.dot}`), el("span", "conta-nome", c.nome || "Conta"), el("span", "conta-nick", c.nick || ""));
  l1.insertAdjacentHTML("beforeend", CHEVRON);
  cab.append(l1);

  const sub = el("div", "conta-sub");
  juntar(sub, [el("span", sit.st, sit.rotulo), sit.problema ? null : textoLocal(c.local)]);
  cab.append(sub);

  if (ehNum(c.nivel)) {
    const n = el("div", "nivel");
    n.append(el("b", "num", `Nv ${fmtInt.format(c.nivel)}`));
    if (ehNum(c.nivelPct)) n.append(barra(c.nivelPct), el("span", "pct num", `${fmtPct.format(c.nivelPct)}%`));
    cab.append(n);
  }

  const s = c.sessao;
  if (ehNum(c.ouro) || ehNum(c.gemas) || s) {
    const m = el("div", "metricas");
    m.append(
      metrica("Ouro", fmtNum(c.ouro)),
      metrica("Gemas", fmtNum(c.gemas)),
      metrica("Ouro/h", fmtNum(s?.ouroHora), "ouro"),
      metrica("XP/h", fmtNum(s?.xpHora), "xp"),
    );
    cab.append(m);
  }

  if (!sit.problema) {
    const f = faixaAchados(c.achados);
    if (f) cab.append(f);
    const p = faixaPvp(c.pvp);
    if (p) cab.append(p);
  }
  if (sit.aviso) cab.append(el("div", `alerta-conta ${sit.avisoCls}`, sit.aviso));

  card.append(cab, detalheConta(c));
  return card;
}

function renderContas() {
  const lista = $("lista-contas");
  const contas = st.contas;
  if (!contas?.length) {
    lista.replaceChildren();
    $("contas-vazio").textContent = contas ? "Nenhuma conta no deck." : st.sessao ? "Aguardando o estado…" : "Aguardando o deck…";
    $("contas-vazio").classList.remove("hidden");
    $("contas-resumo").textContent = "";
    return;
  }
  $("contas-vazio").classList.add("hidden");
  $("contas-resumo").textContent = contas.length === 1 ? "1 conta" : `${contas.length} contas`;
  const ids = new Set(contas.map((c) => c.id));
  for (const id of st.abertas) if (!ids.has(id)) st.abertas.delete(id);
  lista.replaceChildren(...contas.map(cardConta));
}

function passaFiltro(ev) {
  if (st.filtro === "capturas") return ev.tipo === "captura";
  if (st.filtro === "avisos") return AVISOS.has(ev.tipo);
  if (st.filtro === "pvp") return ev.tipo === "pvp";
  return true;
}

function itemEvento(ev) {
  const captura = ev.tipo === "captura";
  const li = el("li", `ev${captura && ev.shiny ? " shiny" : ""}`);
  const icCls = AVISOS.has(ev.tipo) || (ev.tipo === "pvp" && !ev.venci) ? " aviso-ic" : BONS.has(ev.tipo) || (ev.tipo === "pvp" && ev.venci) ? " bom-ic" : "";
  li.append(el("div", `ev-ic${icCls}`, captura && ev.shiny ? "✨" : ICONES[ev.tipo] || "•"));

  const meio = el("div", "ev-meio");
  let texto = ev.texto || ev.tipo || "";
  if (captura && ev.nome) texto = `${ev.shiny ? "Shiny " : ""}${ev.nome}${ehNum(ev.nivel) ? ` · nv ${fmtInt.format(ev.nivel)}` : ""}`;
  meio.append(el("div", "ev-texto", texto.charAt(0).toUpperCase() + texto.slice(1)));
  const sub = el("div", "ev-sub");
  juntar(sub, [ev.conta, ehNum(ev.em) ? tempo(ev.em) : null, captura && ev.depot ? "foi pro depot" : null]);
  meio.append(sub);
  li.append(meio);

  if (captura && ehNum(ev.nota)) {
    const min = st.config?.alertas?.notaMin;
    const n = el("span", `nota${ehNum(min) && ev.nota >= min ? " alta" : ""}`, fmtNota.format(ev.nota));
    n.title = "Nota da Calculadora";
    li.append(n);
  }
  return li;
}

function renderFeed() {
  const visiveis = st.eventos.filter(passaFiltro);
  $("feed").replaceChildren(...visiveis.map(itemEvento));
  const vazio = $("feed-vazio");
  vazio.classList.toggle("hidden", visiveis.length > 0);
  vazio.textContent =
    st.filtro === "capturas" ? "Nenhuma captura ainda." : st.filtro === "avisos" ? "Nenhum aviso. Tudo certo por aqui." : "Nada por aqui ainda.";
  const capturas = st.eventos.filter((e) => e.tipo === "captura");
  const shinies = capturas.filter((e) => e.shiny).length;
  $("atividade-resumo").textContent = capturas.length
    ? `${capturas.length} ${capturas.length === 1 ? "captura" : "capturas"}${shinies ? ` · ${shinies} shiny` : ""}`
    : "";
  aplicarAba();
}

function renderAlertas() {
  const ativo = !!st.sessao && !!st.config;
  $("alertas").disabled = !ativo;
  $("alertas-estado").textContent = ativo ? "" : "precisa do deck online";
  const a = st.config?.alertas;
  if (!a) return;
  for (const k of ALERTAS_BOOL) $(`alerta-${k}`).checked = !!a[k];
  const ligada = ehNum(a.notaMin);
  $("alerta-nota-ligada").checked = ligada;
  $("alerta-nota").disabled = !ligada;
  if (ligada && document.activeElement !== $("alerta-nota")) $("alerta-nota").value = a.notaMin.toFixed(1);
}

async function renderPush() {
  const iosSemTela = ehIos && !ehStandalone();
  $("aviso-ios").classList.toggle("hidden", !iosSemTela);
  const btn = $("btn-push");
  const teste = $("btn-teste");
  const online = !!st.sessao && !!st.config;
  if (!suportaPush()) {
    btn.disabled = teste.disabled = true;
    $("push-estado").textContent = iosSemTela ? "" : "sem suporte";
    return;
  }
  const permissao = Notification.permission;
  const ativas = !!st.config?.push && permissao === "granted";
  $("push-estado").textContent = permissao === "denied" ? "bloqueadas" : ativas ? "ativas" : "desligadas";
  btn.textContent = ativas ? "Desativar notificações" : "Ativar notificações";
  btn.classList.toggle("primary", !ativas);
  btn.disabled = !online || iosSemTela || permissao === "denied";
  teste.disabled = !online || !ativas;
}

function render() {
  renderStatus();
  renderResumo();
  if (!st.pareamento) return;
  const aviso = $("aviso-recusado");
  aviso.classList.toggle("hidden", !st.recusado);
  if (st.recusado) aviso.textContent = `O deck recusou este aparelho (${st.recusado}). Desparear e escanear o QR de novo resolve.`;
  $("tela-app").classList.toggle("stale", !st.sessao);
  renderContas();
  renderFeed();
  renderAlertas();
  renderPush();
}

async function esquecerPareamento() {
  desconectar();
  st.pareamento = null;
  st.config = null;
  st.contas = null;
  st.eventos = [];
  st.abertas.clear();
  st.recusado = null;
  await dbSet("pareamento", null);
  mostrarTela();
}

async function desparear() {
  if (!confirm("Desparear este celular do deck?")) return;
  try {
    if (st.sessao) await enviar({ t: "push", sub: null });
  } catch {}
  await apagarTudo();
}

/** Como se nunca tivesse pareado: sem dados do deck, sem push, sem chaves (nascem outras). */
async function apagarTudo() {
  try {
    const sub = await assinaturaLocal();
    await sub?.unsubscribe();
  } catch {}
  await esquecerPareamento();
  await dbLimpar();
  try { localStorage.clear(); } catch {}
  await carregarChaves();
}

// ---------- início ----------

async function carregarChaves() {
  let chaves = await dbGet("chaves");
  if (!chaves) {
    chaves = await gerarChaves();
    await dbSet("chaves", chaves);
  }
  st.chaves = chaves;
  st.pubCel = await exportarPublica(chaves.publicKey);
}

function ligarEventos() {
  $("btn-escanear").onclick = escanear;
  $("btn-parar-camera").onclick = pararCamera;
  $("form-link").onsubmit = (e) => {
    e.preventDefault();
    esconderErro("erro-link");
    const link = lerLinkPareamento($("input-link").value);
    if (!link) return mostrarErro("erro-link", "Link inválido. Copie o link inteiro mostrado no deck.");
    $("input-link").value = "";
    parear(link);
  };
  for (const k of ALERTAS_BOOL) $(`alerta-${k}`).onchange = enviarAlertas;
  $("alerta-nota-ligada").onchange = () => {
    $("alerta-nota").disabled = !$("alerta-nota-ligada").checked;
    enviarAlertas();
  };
  $("alerta-nota").oninput = enviarAlertas;
  $("btn-push").onclick = () => {
    const acao = st.config?.push && Notification.permission === "granted" ? desativarPush : ativarPush;
    acao().catch((erro) => mostrarErro("erro-push", `Não deu certo: ${erro.message || erro}`)).finally(render);
  };
  $("btn-teste").onclick = () => enviar({ t: "teste" });
  $("btn-desparear").onclick = desparear;
  for (const b of document.querySelectorAll("nav.abas .aba")) b.onclick = () => trocarAba(b.dataset.aba);
  for (const b of document.querySelectorAll(".chip")) {
    b.onclick = () => {
      st.filtro = b.dataset.filtro;
      for (const c of document.querySelectorAll(".chip")) c.setAttribute("aria-pressed", String(c === b));
      renderFeed();
    };
  }
  $("lista-contas").onclick = (e) => {
    const cab = e.target.closest(".conta-cab");
    if (!cab) return;
    const card = cab.parentElement;
    const id = card.dataset.id;
    const aberta = !st.abertas.has(id);
    if (aberta) st.abertas.add(id);
    else st.abertas.delete(id);
    card.classList.toggle("aberta", aberta);
    cab.setAttribute("aria-expanded", String(aberta));
  };
  setInterval(atualizarTempos, 30000);
  addEventListener("online", reconectarAgora);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") {
      atualizarTempos();
      reconectarAgora();
    }
  });
}

async function iniciar() {
  try {
    const aba = localStorage.getItem("aba");
    if (["contas", "atividade", "alertas"].includes(aba)) st.aba = aba;
  } catch {}
  ligarEventos();
  if ("serviceWorker" in navigator) navigator.serviceWorker.register("/sw.js").catch(() => {});
  await carregarChaves();
  st.pareamento = (await dbGet("pareamento")) || null;

  const link = location.hash.length > 1 ? lerLinkPareamento(location.hash) : null;
  if (location.hash) history.replaceState(null, "", location.pathname + location.search);
  if (link) return parear(link);

  mostrarTela();
  conectar();
}

iniciar().catch((erro) => {
  console.error(erro);
  $("status").textContent = "Erro ao iniciar";
  $("status").dataset.s = "err";
});
