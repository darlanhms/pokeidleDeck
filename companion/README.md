# PokeIdle Deck Companion

Um Worker da Cloudflare que faz duas coisas:

- serve a PWA do celular (`public/`), que mostra as contas, as capturas e os alertas do deck;
- repassa as mensagens entre o deck e o celular em `/relay/<sala>` (Durable Object, sem nada gravado).

As mensagens já chegam cifradas de ponta a ponta; o Worker não vê o conteúdo. O protocolo está em
[`../docs/companion.md`](../docs/companion.md).

## Rodar

```sh
npm install
npx wrangler dev      # http://localhost:8787
npm test              # testes da criptografia (node:test)
```

## Publicar

```sh
npx wrangler deploy
```

Funciona no plano gratuito da Cloudflare. O deploy mostra a URL (`https://pokeidle-companion.<conta>.workers.dev`);
coloque essa URL nas configurações do companion no deck. O QR de pareamento aponta para ela.

No iPhone, as notificações só funcionam com o app adicionado à Tela de Início (Compartilhar → Adicionar à Tela de
Início).
