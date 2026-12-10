import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type Relay = "off" | "connecting" | "on";
type Phone = { public: string; name: string; pairedAt: number; push: boolean; online: boolean };
type View = {
  relay: Relay;
  link: string | null;
  qr: string | null;
  phones: Phone[];
  alerts: { shiny: boolean; notaMin: number | null };
  url: string;
};

const RELAY_TEXT: Record<Relay, string> = {
  on: "Conectado ao relay",
  connecting: "Conectando ao relay…",
  off: "Relay desligado",
};

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const qr = $("qr");
const phones = $("phones");
const shiny = $<HTMLInputElement>("alert-shiny");
const notaOn = $<HTMLInputElement>("alert-nota-on");
const nota = $<HTMLInputElement>("alert-nota");
let view: View | null = null;

function render(v: View) {
  view = v;
  qr.innerHTML = v.qr ?? "";
  $("relay-dot").className = `dot ${v.relay}`;
  $("relay-text").textContent = RELAY_TEXT[v.relay];
  if (document.activeElement !== nota) {
    shiny.checked = v.alerts.shiny;
    notaOn.checked = v.alerts.notaMin != null;
    nota.value = String(v.alerts.notaMin ?? 3.5);
    nota.disabled = v.alerts.notaMin == null;
  }
  phones.replaceChildren(
    ...(v.phones.length
      ? v.phones.map((p) => {
          const li = document.createElement("li");
          const name = document.createElement("span");
          name.className = "name";
          name.textContent = p.name;
          const meta = document.createElement("span");
          meta.className = "meta";
          const since = new Date(p.pairedAt).toLocaleDateString("pt-BR");
          meta.textContent = `${p.online ? "online" : "offline"} · ${p.push ? "com alertas" : "sem alertas"} · desde ${since}`;
          const remove = document.createElement("button");
          remove.type = "button";
          remove.textContent = "Desparear";
          remove.addEventListener("click", () => invoke("companion_action", { action: { kind: "unpair", public: p.public } }));
          li.append(name, meta, remove);
          return li;
        })
      : [Object.assign(document.createElement("li"), { className: "empty", textContent: "Nenhum aparelho pareado." })]),
  );
}

function refresh() {
  invoke<View>("companion_state").then(render);
}

function saveAlerts() {
  const value = Number(nota.value.replace(",", "."));
  const notaMin = notaOn.checked && Number.isFinite(value) ? Math.min(10, Math.max(0, value)) : null;
  nota.disabled = !notaOn.checked;
  invoke("companion_action", { action: { kind: "alerts", alerts: { shiny: shiny.checked, notaMin } } });
}

shiny.addEventListener("change", saveAlerts);
notaOn.addEventListener("change", saveAlerts);
nota.addEventListener("change", saveAlerts);
$("copy-link").addEventListener("click", () => {
  if (view?.link) navigator.clipboard.writeText(view.link);
});
listen("companion-changed", refresh);
refresh();
