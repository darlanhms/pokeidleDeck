// Lists the game's Market for the local pokeidle-mcp bridge: the same `market.listar` request the Market screen
// sends, over the game's own socket. It only ever sends that read request (never a buy, sell or cancel), waits at
// least as long between requests as the game itself does, and drops who sold, bought or caught each pokemon.
(() => {
  if (window.top !== window || window.__deckMarket) return;

  // Same pause the game enforces between Market refreshes (shared/atualizar-mercado.mjs).
  const MIN_INTERVAL_MS = 5000;
  const TIMEOUT_MS = 8000;
  const NOT_A_LISTING = new Set(['cotacaoLote', 'leilaoLote', 'especiesFav', 'medias', 'altoFalante', 'criado', 'meus', 'cancelado']);
  const PERSON_FIELDS = ['vendedor', 'vendedorId', 'vendedorNome', 'seller', 'dono', 'comprador'];
  const RANGE_FIELDS = ['nivelMin', 'nivelMax', 'potenciaMin', 'potenciaMax', 'notaMin', 'notaMax', 'bstMin', 'bstMax', 'precoMin', 'precoMax'];

  let socket = null;
  let lastSentAt = 0;
  let waiting = null;
  let queue = Promise.resolve();

  const strip = (listing) => {
    if (!listing || typeof listing !== 'object') return listing;
    const copy = { ...listing };
    for (const field of PERSON_FIELDS) delete copy[field];
    if (copy.ficha && typeof copy.ficha === 'object') {
      const { caughtBy, ...ficha } = copy.ficha;
      copy.ficha = ficha;
    }
    return copy;
  };

  const receive = (ws, data) => {
    if (typeof data !== 'string') return;
    // The game socket is the one that receives the welcome; the page may open other same-host sockets.
    if (data.startsWith('{"t":"welcome"')) socket = ws;
    if (!waiting || !data.startsWith('{"t":"market"')) return;
    let message;
    try {
      message = JSON.parse(data);
    } catch {
      return;
    }
    const tab = String(message.aba ?? '');
    if (NOT_A_LISTING.has(tab) || tab.startsWith('historico')) return;
    // Depending on the filters the game answers in `anuncios`, `linhas` or `itens`, sometimes with an empty one first.
    const lists = [message.anuncios, message.linhas, message.itens].filter(Array.isArray);
    if (!lists.length) return;
    const listings = lists.find((list) => list.length) ?? lists[0];
    // Only the answer to our own request: the Market screen may be asking for a different page or order.
    if (message.ordem !== waiting.order || Number(message.pagina ?? 0) !== waiting.page) return;
    const { resolve } = waiting;
    waiting = null;
    const { anuncios, linhas, itens, ...rest } = message;
    resolve({ ...rest, listings: listings.map(strip) });
  };

  const send = async (filter) => {
    if (!socket || socket.readyState !== 1) throw new Error('the game is not connected in this account');
    const wait = lastSentAt + MIN_INTERVAL_MS - Date.now();
    if (wait > 0) await new Promise((r) => setTimeout(r, wait));
    const order = filter.ordem ?? 'baratos';
    // The game counts pages from 0.
    const page = Number(filter.pagina) > 0 ? Number(filter.pagina) : 0;
    const answer = new Promise((resolve, reject) => {
      waiting = { resolve, order, page };
      setTimeout(() => {
        if (waiting && waiting.resolve === resolve) {
          waiting = null;
          reject(new Error('the game did not answer the Market request'));
        }
      }, TIMEOUT_MS);
    });
    lastSentAt = Date.now();
    socket.send(
      JSON.stringify({
        t: 'market.listar',
        tipo: filter.tipo === 'item' ? 'item' : 'pokemon',
        moeda: filter.moeda ?? '',
        busca: String(filter.busca ?? '').slice(0, 40),
        ordem: order,
        criterios: [],
        elementos: Array.isArray(filter.elementos) ? filter.elementos : [],
        tiposUnidos: true,
        categoria: '',
        soShiny: filter.soShiny === true,
        soP5: false,
        soMega: false,
        soLendario: false,
        soTmElemental: false,
        soTmAoe: false,
        semOutland: false,
        ...Object.fromEntries(RANGE_FIELDS.map((field) => [field, filter[field] ?? ''])),
        pagina: page,
        especieId: 0,
      }),
    );
    return answer;
  };

  Object.defineProperty(window, '__deckMarket', {
    value: Object.freeze({
      // One request at a time, so answers are never mixed up.
      list: (filter) => {
        const result = queue.then(() => send(filter ?? {}));
        queue = result.catch(() => {});
        return result;
      },
    }),
  });

  const Native = window.WebSocket;
  if (typeof Native !== 'function') return;
  window.WebSocket = new Proxy(Native, {
    construct(target, args, newTarget) {
      const ws = Reflect.construct(target, args, newTarget);
      try {
        if (new URL(String(args[0]), location.href).host === location.host) {
          socket ??= ws;
          ws.addEventListener('message', (event) => receive(ws, event.data));
        }
      } catch { }
      return ws;
    },
  });
})();
