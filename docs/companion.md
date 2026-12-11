# Companion no celular

O celular acompanha o deck de longe: o estado das contas, as capturas e os alertas (shiny, nota mínima). Não há
servidor com dados: um Worker da Cloudflare só repassa bytes cifrados entre o deck e o celular, e serve a PWA.

```
Deck (Mac/Win) ──WSS──▶ Worker /relay/<sala> (Durable Object, sem disco) ◀──WSS── PWA no celular
      │
      └── Web Push cifrado (RFC 8291) direto para o serviço de push do celular (Apple/Google)
```

- `companion/` é o Worker (relay + arquivos estáticos da PWA), publicado com `wrangler deploy`.
- O deck guarda tudo: a sala, as chaves, os aparelhos pareados, as assinaturas de push e as regras dos alertas
  (`companion.json` na pasta de dados).
- Com o deck fechado não há nada: nem estado, nem push.

## Codificação

- `b64u`: base64url sem `=`.
- Chave pública P-256: 65 bytes, formato não comprimido (`0x04 || x || y`), em `b64u`.
- ECDH P-256: o segredo é a coordenada x, 32 bytes (`deriveBits(…, 256)` no WebCrypto; `raw_secret_bytes()` no Rust).

## Pareamento (QR)

O deck mostra um QR com a URL:

```
https://<host>/#v=1&r=<sala>&k=<chave pública do deck>&p=<segredo de pareamento>
```

- `sala`: 16 bytes aleatórios em `b64u` (22 caracteres), fixa para o deck.
- `p`: 16 bytes aleatórios em `b64u`, novos cada vez que a janela de pareamento abre; deixam de valer quando ela fecha.
- O que vem depois do `#` não vai ao servidor.

A PWA lê o QR pela câmera (dentro do app instalado) ou abre a URL direto (navegador). Ela gera o próprio par de
chaves P-256 uma vez e guarda no IndexedDB.

## Relay (Worker)

`GET /relay/<sala>?role=deck|phone` com `Upgrade: websocket`. A sala precisa casar com `^[A-Za-z0-9_-]{22}$`.
Um Durable Object por sala, com a API de hibernação; nada é gravado. Mensagens são texto JSON, até 64 KB.

- Um deck por sala: um deck novo derruba o anterior. Até 8 celulares.
- Cada celular ganha um `id` aleatório de 8 caracteres enquanto estiver conectado.

| De → para | Formato |
|---|---|
| deck → relay | `{"to":"<id>"\|"*","d":{…}}` |
| relay → celular | `{"d":{…}}` |
| celular → relay | `{…}` (o próprio quadro) |
| relay → deck | `{"from":"<id>","d":{…}}` |
| relay → deck (eventos) | `{"from":"<id>","ev":"join"\|"leave"}` |
| relay → celular (eventos) | `{"ev":"deck-on"\|"deck-off"}` (ao conectar, o celular recebe o estado atual) |

Ao receber `deck-on`, o celular manda o `hello` de novo.

## Sessão

1. Celular → deck, em claro: `{"t":"hello","v":1,"pub":"<b64u>","n":"<16 bytes b64u>","nome":"<aparelho>","proof":"<b64u>"}`.
   `proof` só no pareamento: `HMAC-SHA256(chave = bytes de p, msg = bytes da chave pública do celular)`.
2. O deck aceita se a chave já está pareada, ou se `proof` confere com o `p` em vigor (e aí guarda o aparelho).
   Resposta em claro: `{"t":"hello","v":1,"n":"<16 bytes b64u>"}`, ou `{"t":"recusado","motivo":"…"}`.
3. Chave da sessão, 32 bytes:
   `HKDF-SHA256(ikm = ECDH, salt = bytes da sala, info = "pokeidle-companion/1" || n_deck || n_celular)`.
4. Daí em diante: `{"t":"msg","c":"<b64u(iv[12] || cifra || tag[16])>"}`, AES-256-GCM, iv aleatório,
   AAD = `"d2p"` (deck → celular) ou `"p2d"` (celular → deck), em ASCII.
5. O texto aberto é JSON com `seq` (1, 2, 3… por sentido e por sessão); quem recebe descarta `seq` que não seja
   maior que o último.

## Mensagens (texto aberto)

Deck → celular:

- `{"t":"config","vapid":"<b64u>","alertas":Alertas,"push":true}` — logo depois do `hello` e sempre que mudar.
  `push` diz se este aparelho tem assinatura de push guardada.
- `{"t":"estado","contas":[Conta]}` — depois do `hello` e quando mudar (no máximo a cada 2 s).
- `{"t":"evento", …Evento}` — cada acontecimento.
- `{"t":"eventos","lista":[Evento]}` — os últimos 80, o mais novo primeiro, logo depois do `hello`.

Celular → deck:

- `{"t":"push","sub":{"endpoint":"…","keys":{"p256dh":"…","auth":"…"}}}` ou `{"t":"push","sub":null}`.
- `{"t":"alertas", …Alertas}` — manda o objeto inteiro.
- `{"t":"teste"}` — o deck manda um push de teste.

### Alertas

```json
{ "shiny": true, "notaMin": 3.5, "semItens": true, "morte": false, "venda": true, "leilao": true, "caiu": true, "pvp": false }
```

`notaMin` pode ser `null` (desligado). Cada chave liga o push do tipo de evento de mesmo nome (`shiny` e `notaMin`
valem para `captura`).

### Conta

Campos que o deck não sabe ainda vêm `null` (conta desligada, na tela de login, ou o jogo ainda não mandou).

```json
{
  "id": "uuid", "nome": "Conta 1", "off": false, "conectada": true, "login": false,
  "rodandoDesde": 1733800000000,
  "nick": "ash", "nivel": 87, "nivelPct": 42.5, "ouro": 1234567, "gemas": 12,
  "local": { "tipo": "hunt", "nome": "Rota 7" },
  "achados": { "lugar": "hunt", "desde": 1733800000000, "shinies": { "vistos": 2, "capturados": 1 },
               "drops": [{ "nome": "Boss Token", "qtd": 3 }] },
  "pvp": { "pontos": 734, "tier": { "id": "ouro", "divisao": "II", "progresso": 0.34 }, "posicao": 1820,
           "vitorias": 212, "derrotas": 175, "sequencia": 3, "naFila": true, "autoFila": true,
           "sessao": { "vitorias": 5, "derrotas": 2, "pontos": 41 },
           "partidas": [{ "oponente": "fulano", "venci": true, "delta": 18, "amistoso": false, "em": 1733800000000 }] },
  "time": [{ "nome": "Charizard", "nivel": 2463, "hp": 5000, "maxHp": 5335, "shiny": false, "ativo": true }],
  "sessao": { "desde": 1733800000000, "abates": 1200, "ouro": 350000, "xp": 9000000, "capturas": 14, "shinies": 0,
              "fugas": 3, "mortes": 1, "ouroHora": 120000, "xpHora": 3100000, "abatesHora": 410, "capturasHora": 5 },
  "estoque": { "recompra": true, "pausada": false, "bolas": 320, "pocoes": 85, "revives": 12 },
  "lives": "Twitch no ar: canal1 (1.2k pts)\nKick: nenhuma live da lista no ar"
}
```

- `local.tipo`: `hunt`, `centro`, `safari`, `torre`, `boss` ou `null`.
- `achados`: os do painel "Sessão" do jogo (zera quando o jogador zera lá), para o lugar da hunt atual. `lugar` é o
  do jogo (`hunt`, `unova`, `outland`…). `shinies` é `null` onde shiny não aparece (outland); `drops` lista os itens
  que caem naquele lugar (na outland: Boss Token, fragmentos, Sacrifice Bone), com `qtd` 0 quando ainda não caiu.
  `null` fora de hunt.
- `pvp`: o ranqueado. `tier.id` é o do jogo (`bronze`, `prata`, `ouro`, `platina`, `diamante`, `mestre`, `graomestre`,
  `challenger`); `sessao` conta só as partidas desde que a página do jogo abriu (amistosos fora); `partidas` são as 10
  últimas, a mais nova primeiro. `null` em conta que nunca entrou no PvP.
- `time`: pela ordem dos slots; `ativo` é o que está em campo.
- `sessao`: desde que a página do jogo abriu; as taxas `…Hora` são da última hora (ou do tempo de sessão, se menor).
- `lives`: texto pronto, uma linha por site, ou `null`.

### Evento

```json
{ "id": "…", "contaId": "uuid", "conta": "Conta 1", "tipo": "captura", "texto": "Conta 1 pegou Gible nv 30, nota 4.1",
  "em": 1733800000000,
  "nome": "Gible", "nivel": 30, "shiny": false, "nota": 4.12, "qualidade": 1.3, "depot": false }
```

`tipo`: `captura` (com os campos do pokémon), `semItens` (o auto-hunt parou sem itens), `morte` (o time caiu e foi
ao centro), `venda` (vendeu no mercado), `leilao` (lance superado), `nivel` (treinador subiu), `evolucao`,
`boss` (boss derrotado), `pvp` (partida ranqueada, com `venci` e `delta`), `caiu` (a conta perdeu a conexão com o jogo por mais de 90 s) e `voltou`. `texto` é sempre
pronto para mostrar.

## Push

O deck tem um par VAPID (P-256) próprio. A PWA assina com `applicationServerKey` = a chave do `config`.

- Envio: `POST <endpoint>`, corpo cifrado em `aes128gcm` (RFC 8291/8188, um registro, `rs = 4096`), cabeçalhos
  `TTL: 86400`, `Urgency: high`, `Content-Encoding: aes128gcm`, `Authorization: vapid t=<JWT ES256>, k=<VAPID b64u>`.
  JWT: `{"aud":"<origem do endpoint>","exp":<agora + 12 h>,"sub":"https://github.com/darlanhms/pokeidleDeck"}`.
- 404/410: a assinatura morreu; o deck apaga.
- Corpo aberto: `{"title":"✨ Shiny!","body":"Conta 2 pegou Gible (nota 4.1)","tag":"captura-…"}`.

Um push por evento cujo tipo está ligado nos alertas. Captura: shiny (se `shiny`) ou nota ≥ `notaMin`, um push só
mesmo que caia nas duas regras.

## Captura no jogo

O jogo manda `{"t":"batalha","ev":[{"k":"capturado","pokemon":{…},"paraDepot":…}]}` pelo socket. A nota é a
"Nota da Calculadora" (0 a 10 dentro da espécie), calculada com os módulos do próprio jogo
(`/shared/nota-pokemon.mjs` + `/shared/linhagem-nota.mjs`) e o catálogo `/assets/creatures.json`. Conferido com
um Charizard P2, qualidade 1.6, IV 162: 3.704, igual ao jogo.
