// O `chrome` que o content script da Rotom Sniper espera, na página do jogo. Fica em `__rotomChrome`, e
// não em `window.chrome`, para o jogo não ver nada diferente (e, no Windows, o `chrome.webview` seguir intacto).
(() => {
  if (window.top !== window) return;
  const MANIFEST = __ROTOM_MANIFEST__;

  // As páginas do jogo recebem o `__TAURI_INTERNALS__` junto com os scripts de início: espera ele existir.
  const call = (cmd, args) =>
    new Promise((resolve, reject) => {
      const attempt = (n) => {
        const invoke = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
        if (typeof invoke === 'function') return invoke(cmd, args).then(resolve, reject);
        if (n > 200) return reject(new Error('sem o deck'));
        setTimeout(() => attempt(n + 1), 50);
      };
      attempt(0);
    });

  const keysOf = (keys) => (keys == null ? null : typeof keys === 'string' ? [keys] : Array.isArray(keys) ? keys : Object.keys(keys));
  const withCallback = (promise, callback) => {
    if (typeof callback === 'function') promise.then((v) => callback(v), () => callback(undefined));
    return promise;
  };
  const eventOf = (list) => ({
    addListener: (f) => list.push(f),
    removeListener: (f) => {
      const i = list.indexOf(f);
      if (i >= 0) list.splice(i, 1);
    },
    hasListener: (f) => list.includes(f),
  });

  const changed = [];
  const messages = [];
  const local = {
    get(keys, callback) {
      const defaults = keys && typeof keys === 'object' && !Array.isArray(keys) ? keys : {};
      return withCallback(call('rotom_storage_get', { keys: keysOf(keys) }).then((found) => Object.assign({}, defaults, found)), callback);
    },
    set(items, callback) {
      return withCallback(call('rotom_storage_set', { items: items || {} }).then(() => undefined), callback);
    },
    remove(keys, callback) {
      return withCallback(call('rotom_storage_remove', { keys: keysOf(keys) || [] }).then(() => undefined), callback);
    },
  };

  window.__rotomChrome = {
    runtime: {
      id: MANIFEST.short_name || 'rotom-sniper',
      lastError: undefined,
      getManifest: () => MANIFEST,
      getURL: (file) => 'deck-rotom:' + file,
      onMessage: eventOf(messages),
      sendMessage() {},
    },
    storage: { local, onChanged: eventOf(changed) },
  };
  window.__rotomChanged = (changes) =>
    changed.slice().forEach((f) => {
      try {
        f(changes, 'local');
      } catch (e) {
        console.error('[deck] Rotom Sniper', e);
      }
    });
  window.__rotomDeliver = (message) =>
    messages.slice().forEach((f) => {
      try {
        f(message, { id: 'deck' }, () => {});
      } catch (e) {
        console.error('[deck] Rotom Sniper', e);
      }
    });

  // O content script carrega o motor por <script src="getURL(...)">. O deck já pôs o motor na página: o
  // pedido vira só o `onload`, que ele usa para seguir.
  const src = Object.getOwnPropertyDescriptor(HTMLScriptElement.prototype, 'src');
  Object.defineProperty(HTMLScriptElement.prototype, 'src', {
    configurable: true,
    enumerable: src.enumerable,
    get() {
      return src.get.call(this);
    },
    set(value) {
      if (String(value).startsWith('deck-rotom:')) {
        queueMicrotask(() => typeof this.onload === 'function' && this.onload(new Event('load')));
        return;
      }
      src.set.call(this, value);
    },
  });
})();
