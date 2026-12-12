<div align="center">

<img src="docs/logo.png" alt="Ícone do PokeIdle Deck" width="160" height="160">

# PokeIdle Deck

**Até 4 contas do [PokeIdle](https://pokeidle.io) numa janela só, com recompra e lives no automático.**

Multiplataforma: macOS e Windows.

[![Baixar](https://img.shields.io/github/v/release/darlanhms/pokeidleDeck?label=baixar&color=f0a63a)](https://github.com/darlanhms/pokeidleDeck/releases/latest)
![macOS 14+](https://img.shields.io/badge/macOS-14%2B-2a2e37?logo=apple)
![Windows 10/11](https://img.shields.io/badge/Windows-10%20%7C%2011-2a2e37?logo=windows)
[![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-2a2e37)](LICENSE)

[macOS](#instalar-no-macos) · [Windows](#instalar-no-windows) · [O que faz](#o-que-ele-faz) · [Extensões](#extensões) · [Companion](#companion-no-celular) · [Assistente de IA](#assistente-de-ia-pokeidle-mcp) · [Primeiros passos](#primeiros-passos) · [Sempre gratuito](#sempre-gratuito)

</div>

> [!TIP]
> **Novo: [Companion no celular](#companion-no-celular).** Veja as contas de qualquer lugar e receba uma notificação
> quando pegar um shiny, um pokémon de nota alta ou quando uma conta parar. Sem servidor guardando nada: tudo passa
> cifrado de ponta a ponta.

---

Um app multiplataforma (macOS e Windows) que joga o [PokeIdle](https://pokeidle.io) em até 4 contas ao mesmo tempo,
numa janela só, e cuida sozinho do que é repetitivo: comprar itens, e assistir às lives da Twitch e da Kick para
ganhar o bônus do jogo.

É o mesmo app nos dois sistemas, com as mesmas funções; cada um usa o navegador embutido do próprio sistema (WebKit no
macOS, WebView2/Edge no Windows). Nasceu como a versão para Mac do
[PokeIdleMulti](https://github.com/artbruno35/PokeIdleMulti), que é só para Windows.

## O que ele faz

### Contas

- De 1 a 4 contas na mesma janela. Cada uma tem o próprio login e os próprios dados, sem misturar com as outras.
- O layout se ajusta ao número de contas: lado a lado, empilhadas ou em grade. Dá para ampliar uma conta e
  alternar entre elas por abas.
- Adicionar, renomear, reordenar (arrastando o cabeçalho de uma conta sobre o de outra), silenciar e desligar
  contas. Uma conta removida pode ser restaurada.
- No cabeçalho de cada conta: o ouro, o tempo jogando, o estado da recompra e o das lives.

### Automações

- **Recompra:** compra pokébolas, poções e revives no Market quando o estoque fica abaixo do mínimo que você
  escolher, sem gastar abaixo de um piso de ouro. Pode pôr a poção escolhida em 1º na fila do "Usar Poções".
- **Espelhar cliques** (no **⋯** da barra de cima): o que você clica numa conta é clicado também nas outras (não é
  modo de economia).
- **ULTRA** e **menos animações:** deixam o jogo mais leve com várias contas abertas.

### Lives da Twitch e da Kick

O jogo dá bônus de XP, captura e shiny em troca dos pontos dos canais dos streamers oficiais. O deck:

- Pega a lista de streamers oficiais do próprio jogo e sabe quem está no ar.
- Deixa as lives tocando escondidas e mudas em cada conta, 2 por site, que é onde os pontos sobem.
- Escolhe as lives sozinho, ou toca a que você fixar numa vaga. Se ela sair do ar, outra cobre até ela voltar.
- Mostra numa **Central das lives** o saldo de pontos em todos os canais e quais já dão para resgatar.
- Resgata em um clique o bônus que você escolher, no pacote que quiser (1h, 3h, 5h ou 10h), ou resgata
  sozinho. Também pega o baú de pontos da Twitch.
- Bloqueia os anúncios das lives.

## Extensões

O deck pode rodar duas extensões feitas pela comunidade para o PokeIdle. Elas vêm **desligadas** e são opcionais.

| Extensão | O que faz | De onde vem |
|---|---|---|
| **Onde caçar** ([/hunt for PokeIdle](https://pokeidleguide.io/#hunt)) | Mostra acima do seu pokémon em campo as melhores hunts por XP/h e ouro/h | Loja de extensões do Firefox |
| **Rotom Sniper** ([Chrome Web Store](https://chromewebstore.google.com/detail/olccbpdjdkbfgondiiaicmlifhbcggmk)) | Compra no Mercado da Comunidade pelas regras que você criar (itens, shiny, P5, nota), mostra seus anúncios e o catálogo | Chrome Web Store |

### Como funcionam

- O código delas **não vem com o deck**. Ao ligar uma extensão pela primeira vez, o deck baixa a versão publicada
  na loja oficial, como um navegador faria, e guarda na pasta de dados.
- A cada abertura o deck confere se saiu uma versão nova e baixa; ela passa a valer na abertura seguinte.
- Ligar ou desligar reabre as contas, já com ou sem a extensão.
- Os problemas e sugestões de cada extensão são com quem a fez; os de como ela roda dentro do deck, aqui.

### Ligar o Onde caçar

1. Clique no **⋯** da barra de cima do deck.
2. Marque **Onde caçar (extensão /hunt)**.
3. O botão da /hunt aparece no jogo, em todas as contas.

### Ligar o Rotom Sniper

1. Clique no **⋯** da barra de cima do deck.
2. Marque **Rotom Sniper (extensão do mercado)**.
3. No **⋯** do cabeçalho de uma conta, **Rotom Sniper…** (o primeiro item) abre o cockpit dela, onde ficam as
   regras de compra, o radar, os anúncios e o catálogo.

No Chrome a extensão tem um cockpit só, que manda cada comando para todas as abas do jogo. No deck **cada conta
tem o próprio cockpit**, com regras, tetos e histórico separados, e um comando (inclusive "comprar esta oferta")
vale só para aquela conta.

> [!WARNING]
> O Rotom Sniper gasta Gemas e Coins sozinho, seguindo as regras que você criar. Confira os tetos de preço antes
> de ligar uma regra. A "Reposição automática" dele faz o mesmo que a **Recompra** do deck: deixe só uma das duas
> ligada em cada conta, senão as duas compram.

## Companion no celular

**As suas contas no bolso.** O deck continua jogando no computador, e o celular mostra o que está acontecendo e avisa
quando vale a pena olhar.

<p align="center">
  <img src="docs/companion-contas-aberta.png" alt="Companion: conta aberta com nível, ouro, ritmo e o time" width="240">
  <img src="docs/companion-atividade.png" alt="Companion: feed de atividade com capturas e notas" width="240">
  <img src="docs/companion-alertas.png" alt="Companion: escolha dos alertas" width="240">
</p>

| | |
|---|---|
| **Contas** | Onde cada conta está caçando, nível do treinador, ouro, gemas, ouro/h e xp/h, o time com o HP de cada pokémon, os números da sessão (abates, capturas, shinies, mortes), o estoque da recompra e as lives tocando. Para quem joga o ranqueado: rank, pontos, o placar da sessão e as últimas partidas do **PvP**. |
| **Atividade** | Cada captura com a **nota do pokémon** (a mesma Nota da Calculadora do jogo), time caído, auto-hunt parado sem itens, vendas no mercado, lance superado no leilão, partidas de PvP e conta que caiu. |
| **Alertas** | Notificação no celular para o que você escolher: shiny, nota mínima, sem itens, time morreu, venda, leilão e conta caiu. |

Funciona no iPhone e no Android, sem loja e sem instalar nada além de um atalho na tela inicial.

### Como ligar

1. Clique em **Companion**, na barra de cima do deck (ao lado do ULTRA). Aparece um QR.
2. Aponte a câmera do celular para o QR. No iPhone, use **Compartilhar → Adicionar à Tela de Início**, abra o app
   pelo ícone e escaneie de novo por dentro dele (é o único jeito de o iPhone mandar notificações).
3. No app, toque em **Ativar notificações** e em **Testar notificação**.

O celular fica pareado: não precisa escanear de novo. O botão **Companion** fica aceso enquanto houver algum celular
pareado. Para tirar um aparelho, abra o **Companion** no deck e clique em **Desparear**; o celular volta ao começo,
sem nenhum dado.

### Privacidade

O deck e o celular conversam por um relay que só repassa mensagens cifradas de ponta a ponta: o servidor não guarda
nada e não consegue ler o que passa. As notificações saem do próprio deck, também cifradas. Com o deck fechado, o
celular não recebe nada.

## Assistente de IA (pokeidle-mcp)

O [pokeidle-mcp](https://github.com/darlanhms/pokeidle-mcp) deixa o Claude (e outros assistentes de IA) consultar os
dados do PokeIdle para te ajudar a decidir: montar um time de PvP, saber se um pokémon é bom para hunt, entender uma
mecânica. Ele lê a wiki, as fichas das espécies (tipos, stats, golpes, alcance e passiva no PvP) e a tabela de tipos
direto do código público do jogo, então acompanha cada atualização.

**Com o deck aberto, ele também enxerga o Mercado ao vivo.** Dá para perguntar, por exemplo, "tem algum dragão P4 com
nota acima de 3,8 à venda em ouro?" e receber os anúncios de verdade, com preço, nota, IVs e alcance no PvP.

### Como ligar

1. Baixe a extensão [`pokeidle-mcp.mcpb`](https://github.com/darlanhms/pokeidle-mcp/releases/latest/download/pokeidle-mcp.mcpb).
   No Claude Desktop, abra **Configurações → Extensões** e arraste o arquivo para essa tela (ou use **Configurações
   avançadas → Instalar extensão…**). Confirme a instalação.
2. Reabra o deck e entre no jogo.
3. Pergunte ao Claude sobre o mercado ou sobre o jogo.

A extensão liga a ponte do deck sozinha (opção "Connect to the PokeIdle Deck", que vem marcada nas configurações dela).
No deck não existe botão para isso: para quem não instalou a extensão, nada muda.

Sem o deck, a extensão continua respondendo sobre a wiki e as espécies. Também dá para usar sem instalar nada, pela
URL pública que está no [README do pokeidle-mcp](https://github.com/darlanhms/pokeidle-mcp#usar-sem-instalar-nada)
(claude.ai, ChatGPT), mas aí sem o Mercado.

### O que a ponte faz e não faz

A ponte só existe se o arquivo `mcp-bridge.json` estiver na pasta de dados do deck. Com ele:

- O deck escuta **só no próprio computador** (`127.0.0.1`), e só responde a quem tem o token do arquivo. Pedidos
  vindos de páginas da web são recusados.
- **Mercado:** pela conta aberta, o deck manda só o pedido de listagem, o mesmo que a tela do Mercado manda, no máximo
  um a cada 5 segundos, como o jogo. **Comprar, vender e cancelar não existem na ponte.** Quem vendeu ou capturou
  cada pokémon é removido da resposta.
- **Regras do jogo:** entrega a tabela de tipos, as hunts e as constantes que o servidor manda ao entrar. Nick, ouro,
  itens, equipe e chat ficam de fora.
- Nada sai do computador: o pokeidle-mcp roda na sua máquina e só fala com o deck e com o `pokeidle.io`.

Para desligar, desmarque a opção na extensão (ou desinstale a extensão) e apague o arquivo `mcp-bridge.json` da pasta
de dados do deck: `~/Library/Application Support/com.darlanhermes.pokeidle-deck` no macOS,
`%APPDATA%\com.darlanhermes.pokeidle-deck` no Windows. Ao reabrir, o deck volta a não abrir nenhuma porta.

## Instalar no macOS

Precisa do macOS 14 (Sonoma) ou mais novo. Funciona em Mac com Apple Silicon e com Intel.

1. Baixe o arquivo `PokeIdle Deck_<versão>_universal.dmg` do último lançamento, na página de
   [Releases](https://github.com/darlanhms/pokeidleDeck/releases).
2. Abra o `.dmg` e arraste o **PokeIdle Deck** para a pasta **Aplicativos**.
3. Abra o **PokeIdle Deck** pela pasta Aplicativos. Na primeira vez o macOS bloqueia; siga o passo abaixo.

### Liberar na primeira vez ("Abrir Mesmo Assim")

O app não é assinado pela Apple (isso exige uma conta paga de desenvolvedor), então o macOS avisa que não
consegue verificar quem fez o app e não abre. Para liberar:

1. Abra o app uma vez e feche o aviso.
2. Abra **Ajustes do Sistema → Privacidade e Segurança**.
3. Role até a mensagem sobre o **PokeIdle Deck** e clique em **Abrir Mesmo Assim**.
4. Confirme com a senha do Mac ou o Touch ID.

Das próximas vezes ele abre direto.

Se em vez disso o macOS disser que o app **está danificado**, rode no Terminal e abra de novo:

```
xattr -cr "/Applications/PokeIdle Deck.app"
```

## Instalar no Windows

Precisa do Windows 10 ou 11 (64 bits).

1. Baixe o arquivo `PokeIdle Deck_<versão>_x64-setup.exe` do último lançamento, na página de
   [Releases](https://github.com/darlanhms/pokeidleDeck/releases).
2. Abra o instalador. Ele instala só para o seu usuário, sem pedir senha de administrador.
3. Se o Windows não tiver o WebView2 (o motor do Edge), o instalador baixa sozinho.

### Liberar na primeira vez ("Executar assim mesmo")

O instalador não é assinado, então o Windows SmartScreen pode avisar que "o Windows protegeu o computador":

1. Clique em **Mais informações**.
2. Clique em **Executar assim mesmo**.

Com o **Controle Inteligente de Aplicativos** (Smart App Control) ligado, o Windows pode bloquear o app sem dar
opção de abrir, porque ele não tem assinatura digital. Nesse caso não há como liberar só o deck: o controle precisa
estar desligado ou em avaliação (Segurança do Windows → Controle de aplicativos e do navegador). Desligá-lo não tem
volta sem reinstalar o Windows.

### Primeiros passos

1. Na primeira conta, entre no PokeIdle normalmente.
2. Para mais contas, clique em **Nova conta** na barra de cima.
3. Para as lives, abra a pílula **Lives** na barra de cima e entre na Twitch e na Kick em cada conta, pelos
   avisos "Entrar na Twitch" e "Entrar na Kick". No Windows o login da Twitch abre numa janela à parte, que fecha
   sozinha quando você entra. Vincule também a Twitch e a Kick dentro do jogo, senão os pontos não viram bônus.

## Sempre gratuito

O PokeIdle Deck é e vai continuar **gratuito**, sem versão paga, anúncio ou função bloqueada. O código é aberto,
sob a [licença MIT](LICENSE).

Ajuda e sugestões são muito bem-vindas:

- **Achou um problema ou tem uma ideia?** Abra uma [issue](https://github.com/darlanhms/pokeidleDeck/issues)
  contando o que aconteceu (sistema, versão do deck e, se der, o passo a passo para repetir).
- **Quer mexer no código?** Abra um pull request; a seção abaixo mostra como rodar o projeto.
- **Gostou?** Uma estrela no repositório e indicar o deck para outros jogadores já ajudam bastante.

## Para desenvolvedores

```
npm install
npm run tauri dev
```

Testes: `npm test` e `cargo test` em `src-tauri`. Os autotestes que abrem o app estão em `SPIKE.md`.

### Companion em desenvolvimento

O relay e a PWA ficam em `companion/` (um Worker da Cloudflare); o protocolo está em `docs/companion.md`. O deck de
desenvolvimento (`npm run tauri dev`) fala com um **relay local**, nunca com o de quem usa:

```
npm run companion        # relay + PWA locais em http://localhost:8787
npm run tauri dev        # em outro terminal
```

| Ambiente | Relay | Quem usa |
|---|---|---|
| Local | `http://localhost:8787` (`npm run companion`) | padrão do `tauri dev` |
| Staging | `https://pokeidle-companion-staging.<conta>.workers.dev` | testar no celular de verdade |
| Produção | `https://pokeidle-companion.<conta>.workers.dev` | o deck instalado (release) |

O celular não abre `localhost` nem funciona sem HTTPS (câmera e notificações), então para testar no celular publique
em staging e aponte o deck para lá:

```
npm --prefix companion run deploy:staging
DECK_COMPANION_URL=https://pokeidle-companion-staging.<conta>.workers.dev npm run tauri dev
```

A produção sobe sozinha com a tag de versão (abaixo), depois que o deck foi gerado. A PWA e o relay de produção
atendem todo mundo que usa o deck, então só suba a tag com a mudança testada em staging.

Para lançar uma versão, suba uma tag `v*`. O GitHub Actions (`.github/workflows/release.yml`) roda os testes,
gera o `.dmg` universal do macOS e o instalador `.exe` do Windows, publica os dois no Release e, por último,
publica a PWA e o relay do Companion na Cloudflare (precisa dos segredos `CLOUDFLARE_API_TOKEN` e
`CLOUDFLARE_ACCOUNT_ID` no repositório):

```
git tag v0.3.0
git push origin v0.3.0
```
