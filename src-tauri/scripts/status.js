// O que o companion no celular mostra de cada conta: o estado do jogo (time, local, nível, ouro), o ritmo da
// sessão e os acontecimentos (capturas com a "Nota da Calculadora" do jogo, time caído, vendas…). O deck lê o
// resumo pelo report.js (`__deckStatus.summary`) e recebe cada acontecimento por `account_event`.
(() => {
  if (window.top !== window || window.__deckStatus) return;

  const WINDOW_MS = 60 * 60 * 1000;
  const invoke = (cmd, args) => {
    const attempt = (n) => {
      const call = window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke;
      if (typeof call === 'function') return call(cmd, args).catch(() => { });
      if (n < 100) setTimeout(() => attempt(n + 1), 100);
    };
    attempt(0);
  };
  const emit = (event) => invoke('account_event', { event });
  // O script do deck não tem URL base: o import precisa do endereço completo do jogo.
  const game = (path) => new URL(path, location.origin).href;
  const num = (v) => (Number.isFinite(Number(v)) ? Number(v) : null);

  // Mesma remontagem do jogo (shared/estado-delta.mjs): `cheio` recomeça; `pkMud` troca o pokémon inteiro.
  let fields = null;
  let pokemons = new Map();
  let hunts = [];
  const merge = (part) => {
    if (!part || typeof part !== 'object') return;
    const { cheio, pokemons: list, pkMud, pkFora, dexMud, dexFora, ...rest } = part;
    if (cheio || !fields) {
      fields = rest;
      pokemons = new Map((list ?? []).map((p) => [p.id, p]));
      return;
    }
    Object.assign(fields, rest);
    if (list) pokemons = new Map(list.map((p) => [p.id, p]));
    for (const p of pkMud ?? []) pokemons.set(p.id, p);
    for (const id of pkFora ?? []) pokemons.delete(id);
  };

  const session = { since: null, kills: 0, gold: 0, xp: 0, captures: 0, shinies: 0, escapes: 0, deaths: 0 };
  const recent = [];
  const remember = (kind, gold = 0, xp = 0) => {
    const now = Date.now();
    recent.push([now, kind, gold, xp]);
    while (recent.length && recent[0][0] < now - WINDOW_MS) recent.shift();
  };

  // Achados da sessão do jogo (o painel "Sessão": shinies vistos e capturados, drops da outland), lidos de onde o
  // próprio jogo guarda (localStorage, a cada 2 s), para bater com o que ele mostra. Zera quando o jogador zera lá.
  let session_mod = null;
  import(game('/sessao-hunt.mjs')).then((m) => { session_mod = m; }).catch(() => { });
  const findsSummary = () => {
    if (!fields?.nick || !fields.huntSlug) return null;
    let saved = null;
    try { saved = JSON.parse(localStorage.getItem(`sessao-hunt:${String(fields.nick).toLowerCase()}`) ?? 'null'); } catch { }
    if (!saved) return null;
    const hunt = hunts.find((h) => h.slug === fields.huntSlug);
    const lugar = session_mod?.lugarDaHunt?.(hunt) ?? (hunt?.area === 'outland' ? 'outland' : 'hunt');
    const visible = session_mod?.achadosVisiveis?.(saved, lugar);
    const count = (k) => Number(saved[k]) || 0;
    const drops = (session_mod?.DROPS_SESSAO ?? [])
      .filter((d) => (visible ? visible.has(d.campo) : d.onde === lugar))
      .map((d) => ({ nome: d.nome, qtd: count(d.campo) }));
    const shinies = !visible || visible.has('shiniesVistos') ? { vistos: count('shiniesVistos'), capturados: count('shinies') } : null;
    return { lugar, desde: Date.now() - (Number(saved.ms) || 0), shinies, drops };
  };

  // PvP: o rank (tier e divisão pelo pvp-rank.mjs do jogo), a fila e as partidas. Cada partida chega no pacote
  // `pvp` (`partida`, ou `naoVistas` as que rolaram com o jogo fechado); a sessão conta só as desta página.
  let rank_mod = null;
  import(game('/shared/pvp-rank.mjs')).then((m) => { rank_mod = m; }).catch(() => { });
  const pvp = { pontos: null, posicao: null, vitorias: null, derrotas: null, sequencia: null, naFila: null,
    sessao: { vitorias: 0, derrotas: 0, pontos: 0 }, partidas: [], vistas: new Set() };
  const pvpMatch = (p, live) => {
    if (!p || p.id == null || pvp.vistas.has(p.id)) return;
    pvp.vistas.add(p.id);
    const delta = Number(p.delta) || 0;
    const em = Date.parse(p.criadoEm ?? '') || Date.now();
    const rival = String((typeof p.oponente === 'object' ? p.oponente?.nick : p.oponente) ?? '?');
    pvp.partidas.unshift({ oponente: rival, venci: !!p.venci, delta, amistoso: !!p.amistoso, em });
    pvp.partidas.length = Math.min(pvp.partidas.length, 10);
    if (p.pontos != null) pvp.pontos = Number(p.pontos);
    if (p.posicao != null) pvp.posicao = Number(p.posicao) || null;
    if (p.vitorias != null) pvp.vitorias = Number(p.vitorias);
    if (p.derrotas != null) pvp.derrotas = Number(p.derrotas);
    if (p.sequencia != null) pvp.sequencia = Number(p.sequencia);
    if (!live || p.amistoso) return;
    pvp.sessao[p.venci ? 'vitorias' : 'derrotas'] += 1;
    pvp.sessao.pontos += delta;
    const sinal = delta >= 0 ? `+${delta}` : `${delta}`;
    const mudou = p.promoveu ? ', subiu de divisão' : p.rebaixou ? ', caiu de divisão' : '';
    emit({ tipo: 'pvp', venci: !!p.venci, delta,
      texto: `${p.venci ? 'venceu contra' : 'perdeu para'} ${rival} no PvP (${sinal} pontos${mudou})` });
  };
  const onPvp = (m) => {
    if (m.rank) {
      if (m.rank.pontos != null) pvp.pontos = Number(m.rank.pontos);
      if (m.rank.vitorias != null) pvp.vitorias = Number(m.rank.vitorias);
      if (m.rank.derrotas != null) pvp.derrotas = Number(m.rank.derrotas);
      if (m.rank.sequencia != null) pvp.sequencia = Number(m.rank.sequencia);
    }
    if (m.posicao !== undefined) pvp.posicao = Number(m.posicao) || null;
    if (m.fila) pvp.naFila = !!m.fila.na;
    for (const p of m.naoVistas ?? []) pvpMatch(p, false);
    if (m.partida) {
      pvp.naFila = false;
      pvpMatch(m.partida, true);
    }
  };
  const pvpSummary = () => {
    const pontos = pvp.pontos ?? (fields?.pvp?.pontos != null ? Number(fields.pvp.pontos) : null);
    const autoFila = !!fields?.automation?.pvpAutoFila;
    // Quem nunca jogou o ranqueado também tem `pvp.pontos` (0, o inicial): só aparece quem joga.
    const jogou = (pontos ?? 0) > 0 || pvp.partidas.length > 0 || autoFila || !!pvp.naFila
      || (pvp.vitorias ?? 0) + (pvp.derrotas ?? 0) > 0 || Number(fields?.pvp?.partidas) > 0;
    if (!jogou) return null;
    let tier = null;
    try {
      const r = pontos == null ? null : rank_mod?.rankComVaga(pontos, pvp.posicao);
      if (r) tier = { id: r.tierId, divisao: r.divisaoNum || null, progresso: r.progresso ?? null };
    } catch { }
    return {
      pontos, tier, posicao: pvp.posicao, vitorias: pvp.vitorias, derrotas: pvp.derrotas, sequencia: pvp.sequencia,
      naFila: pvp.naFila, autoFila, sessao: { ...pvp.sessao }, partidas: pvp.partidas.slice(),
    };
  };

  // A curva de XP do treinador vem do próprio jogo; sem ela o nível aparece sem a barra.
  let xpOfLevel = null;
  import(game('/shared/boost-atrasados.mjs')).then((m) => { xpOfLevel = m.xpTotalDoNivel; }).catch(() => { });

  const levelPct = () => {
    const level = num(fields?.level), xp = num(fields?.xp);
    if (!xpOfLevel || level == null || xp == null) return null;
    try {
      const from = xpOfLevel(level), to = xpOfLevel(level + 1);
      if (!(to > from)) return null;
      return Math.max(0, Math.min(100, Math.round(((xp - from) / (to - from)) * 1000) / 10));
    } catch {
      return null;
    }
  };

  const place = () => {
    if (!fields) return null;
    if (fields.noCentro) return { tipo: 'centro', nome: 'No centro' };
    if (fields.safari?.dentro) return { tipo: 'safari', nome: 'Safari' };
    if (fields.torre) return { tipo: 'torre', nome: fields.torre.andar ? `Torre, andar ${fields.torre.andar}` : 'Torre' };
    if (fields.boss?.nome) return { tipo: 'boss', nome: `Boss: ${fields.boss.nome}` };
    if (fields.huntSlug) {
      const hunt = hunts.find((h) => h.slug === fields.huntSlug);
      return { tipo: 'hunt', nome: hunt?.nome ?? fields.huntSlug };
    }
    return null;
  };

  function summary() {
    if (!fields) return null;
    const now = Date.now();
    const span = Math.max(60 * 1000, Math.min(WINDOW_MS, now - (session.since ?? now)));
    const perHour = (pick) => Math.round(recent.reduce((s, r) => s + pick(r), 0) * (3600 * 1000 / span));
    const team = [...pokemons.values()]
      .filter((p) => p.slot != null)
      .sort((a, b) => a.slot - b.slot)
      .map((p) => ({ nome: p.nome, nivel: num(p.level), hp: num(p.hp), maxHp: num(p.maxHp), shiny: !!p.shiny, ativo: p.id === fields.activeId }));
    return {
      nick: fields.nick ?? null,
      nivel: num(fields.level),
      nivelPct: levelPct(),
      ouro: num(fields.gold),
      gemas: num(fields.orbs),
      local: place(),
      achados: findsSummary(),
      pvp: pvpSummary(),
      time: team,
      sessao: {
        desde: session.since,
        abates: session.kills, ouro: session.gold, xp: session.xp, capturas: session.captures, shinies: session.shinies,
        fugas: session.escapes, mortes: session.deaths,
        ouroHora: perHour((r) => r[2]),
        xpHora: perHour((r) => r[3]),
        abatesHora: perHour((r) => (r[1] === 'kill' ? 1 : 0)),
        capturasHora: perHour((r) => (r[1] === 'capture' ? 1 : 0)),
      },
    };
  }

  // A nota sai dos módulos do próprio jogo, com o catálogo de espécies e a linhagem (evoluir nunca baixa a nota).
  // Carrega na primeira captura, não na abertura.
  let rater = null;
  const loadRater = () => {
    rater ??= (async () => {
      const [nota, linhagem, mistico] = await Promise.all([
        import(game('/shared/nota-pokemon.mjs')),
        import(game('/shared/linhagem-nota.mjs')),
        import(game('/shared/mistico.mjs')).catch(() => null),
      ]);
      const read = (url) => fetch(url).then((r) => (r.ok ? r.json() : null)).catch(() => null);
      const parts = await Promise.all(
        ['/assets/creatures.json', '/assets/creatures-novos.json', '/assets/creatures-outland-novos.json'].map(read),
      );
      const list = parts.flatMap((p) => p?.creatures ?? []);
      if (!list.length) throw new Error('sem catálogo');
      const byId = new Map(list.map((c) => [c.pokeId, c]));
      const byName = new Map(list.map((c) => [c.name, c]));
      linhagem.anotarLinhagemDaNota(list, (id) => byId.get(id));
      const legendary = (pk, esp) => {
        try { return !!mistico?.ehLendarioOuMitico?.(esp?.pokeId ?? pk.speciesId); } catch { return false; }
      };
      return (pk) => {
        if (typeof pk.nota === 'number') return pk.nota;
        const esp = byId.get(pk.speciesId) ?? byName.get(pk.nome) ?? null;
        if (!esp || legendary(pk, esp)) return null;
        const n = nota.notaDePokemon(pk, esp);
        return Number.isFinite(n) ? n : null;
      };
    })().catch(() => {
      rater = null;
      return null;
    });
    return rater;
  };

  const captured = async (e) => {
    const pk = e.pokemon;
    if (!pk) return;
    session.captures += 1;
    if (pk.shiny) session.shinies += 1;
    remember('capture');
    let nota = typeof pk.nota === 'number' ? pk.nota : null;
    if (nota == null) {
      try {
        const rate = await loadRater();
        nota = rate ? rate(pk) : null;
      } catch { }
    }
    emit({
      tipo: 'captura',
      nome: String(pk.nome ?? ''),
      nivel: Number(pk.level) || 0,
      shiny: !!pk.shiny,
      nota: nota == null ? null : Math.round(nota * 1000) / 1000,
      qualidade: Number(pk.quality ?? pk.qualidade) || null,
      depot: !!e.paraDepot,
    });
  };

  const fmt = (n) => Number(n || 0).toLocaleString('pt-BR');

  const onEvent = (e) => {
    switch (e?.k) {
      case 'morte':
        if (e.quem === 'selvagem' && !e.safari) {
          session.kills += 1;
          const gold = (Number(e.ouro) || 0) + (Number(e.ouroLoot) || 0);
          const xp = Number(e.xpTreinador ?? e.xp) || 0;
          session.gold += gold;
          session.xp += xp;
          remember('kill', gold, xp);
        }
        break;
      case 'bossMorto':
        emit({ tipo: 'boss', texto: `derrotou o boss ${e.nome ?? ''}`.trim() });
        break;
      case 'capturado':
        captured(e);
        break;
      case 'fugiu':
        session.escapes += 1;
        break;
      case 'centro':
        if (e.motivo === 'morte') {
          session.deaths += 1;
          emit({ tipo: 'morte', texto: 'o time caiu e foi para o centro' });
        }
        break;
      case 'autoHuntSemItens':
        emit({ tipo: 'semItens', texto: 'o auto-hunt parou: acabaram os itens' });
        break;
      case 'levelup':
        if (e.quem === 'treinador') emit({ tipo: 'nivel', texto: `treinador subiu para o nível ${fmt(e.level)}` });
        break;
      case 'evolucao':
        emit({ tipo: 'evolucao', texto: `${e.de ?? 'um pokémon'} evoluiu para ${e.nome ?? '?'}` });
        break;
      case 'marketVendido': {
        const value = e.moeda === 'orb' ? `${fmt(e.valor)} gemas` : `${fmt(e.valor)} de ouro`;
        emit({ tipo: 'venda', texto: `vendeu ${e.descricao ?? 'um anúncio'} no mercado por ${value}` });
        break;
      }
      case 'leilaoSuperado':
        emit({ tipo: 'leilao', texto: `superaram o seu lance${e.descricao ? ` em ${e.descricao}` : ''} no leilão` });
        break;
    }
  };

  const WANTED = /^\{"t":"(welcome|estado|batalha|pvp)"/;
  const receive = (data) => {
    if (typeof data !== 'string' || !WANTED.test(data)) return;
    let m;
    try {
      m = JSON.parse(data);
    } catch {
      return;
    }
    if (m.t === 'welcome') {
      if (Array.isArray(m.hunts)) hunts = m.hunts;
      merge({ ...(m.estado ?? {}), cheio: true });
      session.since ??= Date.now();
    } else if (m.t === 'estado') {
      merge(m.estado);
    } else if (m.t === 'pvp') {
      onPvp(m);
    } else {
      for (const e of m.ev ?? []) onEvent(e);
    }
  };

  Object.defineProperty(window, '__deckStatus', { value: Object.freeze({ summary }) });

  const Native = window.WebSocket;
  if (typeof Native !== 'function') return;
  window.WebSocket = new Proxy(Native, {
    construct(target, args, newTarget) {
      const ws = Reflect.construct(target, args, newTarget);
      try {
        if (new URL(String(args[0]), location.href).host === location.host) {
          ws.addEventListener('message', (ev) => receive(ev.data));
        }
      } catch { }
      return ws;
    },
  });
})();
