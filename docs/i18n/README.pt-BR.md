<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Comande a IA no Seu Próprio Computador, Sem o Imposto da Nuvem

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Seu Cockpit Cirúrgico Nativo para Engenharia de Software com IA • `$0` Para Sempre no VS Code e CLI • 0% de Markup em Tokens

[![Lançamento](https://img.shields.io/badge/Lançamento-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Testes Verificados](https://img.shields.io/badge/Testes_Verificados-576_Aprovados-2ea44f.svg?style=flat-square)](#-o-que-você-realmente-sente-velocidade-e-segurança-verificadas)
[![Arquitetura](https://img.shields.io/badge/Arquitetura-97.01%25_Soberana-22d3ee.svg?style=flat-square)](#-para-mantenedores-arquitetura-limpa-em-5-minutos)
[![Markup de Tokens](https://img.shields.io/badge/Markup_de_Tokens-0%25_Para_Sempre-ec4899.svg?style=flat-square)](#-duas-portas-um-motor-feito-para-desenvolvedores-equipes-e-stakeholders)
[![Licença](https://img.shields.io/badge/Licença-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Nunca usou um cockpit de programação com IA antes? Comece bem aqui.</b><br/>
  O <b>HEAV3NS-MICRO</b> permite que a IA leia seu projeto, proponha edições a lápis antes de tocar seus arquivos, desfaça qualquer erro com um clique e até opere aplicativos desktop com segurança — rodando nativamente no <b>seu próprio computador</b> com <b>65+ provedores de IA</b>, modelos locais gratuitos e o <b>plano do ChatGPT, Claude ou Gemini que você já paga</b>, com <b>0% de markup para sempre</b>.
</p>

<p align="center">
  <a href="../../README.md">English</a> ·
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="README.ja-JP.md">日本語</a> ·
  <a href="README.vi.md">Tiếng Việt</a> ·
  <a href="README.id.md">Bahasa Indonesia</a> ·
  <a href="README.ko-KR.md">한국어</a> ·
  <a href="README.es-419.md">Español</a> ·
  <a href="README.pt-BR.md">Português</a> ·
  <a href="README.ru.md">Русский</a> ·
  <a href="README.uk.md">Українська</a> ·
  <a href="README.fr.md">Français</a> ·
  <a href="README.de.md">Deutsch</a> ·
  <a href="README.zh-TW.md">繁體中文</a> ·
  <a href="README.hi.md">हिन्दी</a> ·
  <a href="README.tr.md">Türkçe</a> ·
  <a href="README.it.md">Italiano</a> ·
  <a href="README.pl.md">Polski</a> ·
  <a href="README.ar.md">العربية</a> ·
  <a href="README.ca.md">Català</a>
</p>

</div>

---

## 🧭 Comece Pelo Que Você Veio Fazer Aqui

Você não precisa ler esta página como um manual. Vá direto para o que importa para você agora:

| Quem Você É / O Que Você Quer | Vá Direto Para | Tempo Necessário |
| :--- | :--- | :---: |
| **Totalmente novo em agentes de programação com IA** — *"Explique o que isso faz em linguagem simples."* | [Por Que Construímos Isso (Missão e Esperança)](#-nossa-missão-e-esperança-por-que-este-projeto-existe) → [Assista às 5 Animações](#-veja-como-funciona-em-60-segundos-sem-jargões) | 2 min |
| **Desenvolvedor(a)** — *"Deixe-me testar de graça sem chaves de API e ver como se compara."* | [Experimente em 30 Segundos](#-experimente-em-30-segundos-sem-chaves-de-api) · [Padrões da Indústria vs. Nossa Estratégia](#-padrões-da-indústria-hoje-vs-nossa-estratégia) | 1 min |
| **Fundador(a), Gestor(a) ou Stakeholder** — *"Mostre os números de preço, segurança e roadmap."* | [Duas Portas, Um Motor](#-duas-portas-um-motor-feito-para-desenvolvedores-equipes-e-stakeholders) · [Marcos e Roadmap de 4 Horizontes](#-marcos-entregues-e-os-quatro-horizontes-pela-frente) | 3 min |
| **Mantenedor(a) ou Contribuidor(a)** — *"Mostre como o código se mantém limpo e como rodar os testes."* | [Laboratório de 5 Minutos para Mantenedores](#-para-mantenedores-arquitetura-limpa-em-5-minutos) · [Velocidade e Segurança Verificadas](#-o-que-você-realmente-sente-velocidade-e-segurança-verificadas) | 5 min |

---

## 🎯 Nossa Missão e Esperança: Por Que Este Projeto Existe

> [!IMPORTANT]
> **Nossa Missão:** Dar a cada pessoa construtora, equipe e mantenedor(a) de código aberto um **cockpit rápido, sereno, reversível e sob controle do usuário** para engenharia de software autônoma — rodando nativamente no seu próprio hardware, com **zero inchaço de navegador**, **zero markup em tokens** e o **julgamento humano sempre no comando**.

### O Problema Que Todo Mundo Sente Hoje

Os modelos de IA cruzaram uma fronteira histórica: hoje eles conseguem ler repositórios inteiros, escrever funcionalidades, corrigir bugs, rodar testes e clicar em aplicativos reais em segundos.

Mesmo assim, a maioria das ferramentas de programação com IA ainda força você a aceitar uma troca desconfortável:
- **Abas pesadas de navegador** que devoram gigabytes de RAM enquanto fazem você vigiar alterações linha por linha.
- **Bitributação:** pagar `$20–$49/assento/mês` por um wrapper de editor *em cima* do plano do ChatGPT, Claude ou API que você já paga — muitas vezes com markups ocultos nos tokens.
- **Ansiedade silenciosa:** ficar se perguntando se o próximo comando da IA vai sobrescrever um arquivo não salvo, queimar `$40` em um loop acidental, clicar no botão errado na sua tela ou ler seus segredos do `.env`.

### O Que Esperamos Que Este Projeto Se Torne

O **`HEAV3NS-MICRO`** nasceu de uma convicção simples: **a inteligência de software deve pertencer às pessoas que constroem o software, não a um intermediário alugado na nuvem.**

Esperamos que esta plataforma ajude a criar uma era de construção mais calma e artesanal, onde:
1. **O seu computador é a base principal.** Compilado em Rust puro e Swift/AppKit nativo do macOS, tudo roda localmente no seu próprio hardware — rápido, silencioso e até capaz de operar **100% offline** com modelos de IA locais.
2. **Delegar com ousadia é totalmente seguro.** Toda edição começa a lápis antes de tocar o disco, cada passo tem um ponto de restauração com um clique (mesmo fora do Git) e cinco travas físicas de segurança ficam entre um erro da IA e seus dados privados.
3. **Boas ferramentas multiplicam seu ofício em vez de prender você.** Comece grátis para sempre dentro do VS Code ou do seu terminal (`MEOWACC-VS` Classic), conecte qualquer um dos **65+ provedores** ou suas assinaturas de IA existentes com **0% de markup**, e dê o próximo passo para o cockpit nativo do Mac apenas quando quiser velocidade multi-janela e enxames paralelos.

![Duas Portas, Um Motor Soberano — Classic ($0 no VS Code) e Native Mac ($8/mês) convergindo para o núcleo Rust do HEAV3NS-MICRO em 65+ provedores com 0% de markup](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Veja Como Funciona em 60 Segundos (Sem Jargões)

Se você nunca usou um agente autônomo de programação antes, esqueça os jargões técnicos. Tudo o que o `HEAV3NS-MICRO` faz se resume a **cinco ideias cotidianas de segurança e velocidade** que você pode ver em movimento abaixo.

![Ciclo Operacional do Cockpit Cirúrgico — Seletor de Postura de 5 Paradas, Cassete Rewind SHA-256 e Enxame de 4 Pods dentro do Confinamento Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Rascunhe a Lápis Primeiro. Desfaça Tudo com Um Clique.
**O que acontece hoje:** A maioria das ferramentas de IA escreve diretamente sobre seus arquivos reais. Se algo der errado em uma pasta bagunçada (ou em uma pasta sem Git), desembaraçar o estrago sobra para você.
**O que acontece aqui:** Você escolhe quanta liberdade a IA tem (`Apenas Observar`, `Perguntar Antes`, `Pré-visualizar Edições` ou `Piloto Automático`). As mudanças são rascunhadas primeiro em uma **folha de rascunho a lápis** para você inspecionar o diff antes de salvar — e um **instantâneo automático de Máquina do Tempo** permite voltar tanto os arquivos quanto o estado da conversa com um clique.

![Animação de Rascunhe a Lápis Primeiro e Desfaça Tudo com Um Clique](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Tarefas Rápidas Nunca Esperam Atrás de Tarefas Lentas (`3.65×` Mais Rápido)
**O que acontece hoje:** Agentes ingênuos executam um passo por vez como um engarrafamento em pista única — três leituras rápidas de arquivos ficam paradas atrás de uma edição lenta. Ou pior, bots paralelos editam o mesmo arquivo ao mesmo tempo e o corrompem.
**O que acontece aqui:** Tarefas somente de leitura disparam por **vias expressas paralelas**, enquanto edições de arquivos entram ordenadamente em uma **única faixa de escrita com trava** — reduzindo nosso benchmark ao vivo de múltiplas etapas de `190 ms` para `52 ms` (**`3.65×` mais rápido**) com zero colisões de arquivos.

![Animação de Tarefas Rápidas Nunca Esperam Atrás de Tarefas Lentas](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Olhe Duas Vezes Antes de Clicar — E Você Sempre Segura o Volante
**O que acontece hoje:** Scripts típicos de automação de tela tiram capturas lentas de `~8.5 s`, clicam às cegas em coordenadas antigas (acertando pop-ups por engano) ou disputam com você o controle do seu próprio mouse.
**O que acontece aqui:** A visão nativa de tela do macOS lê a estrutura viva da interface em **`13.45 ms`**, verifica se um botão não está bloqueado por um pop-up *antes* de clicar, confirma se o botão realmente mudou de estado *depois* de clicar e **pausa no instante em que você toca no mouse ou teclado**.

![Animação de Olhe Duas Vezes Antes de Clicar e Segure o Volante](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Nunca Pague Duas Vezes Pelo Mesmo Contexto — Nunca Trave no Meio da Tarefa
**O que acontece hoje:** Em tarefas longas, ferramentas de IA reenviam páginas de histórico antigo a cada turno — fazendo a conta de tokens disparar (queima de `$47`) — e travam completamente se uma API atingir o limite de taxa ou ficar sem créditos.
**O que acontece aqui:** **Marcadores inteligentes de memória** mantêm o contexto anterior em cache (reduzindo o custo modelado de agentes de tela em múltiplas etapas em **`~94%`**). Se uma API tarifada atingir um limite no meio da tarefa, uma troca automática redireciona perfeitamente para a sua **assinatura `$0` já existente do ChatGPT/Claude** ou **Ollama local** para que sua tarefa termine sem perder uma única frase.

![Animação de Nunca Pague Duas Vezes Pelo Contexto e Nunca Trave no Meio da Tarefa](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Cinco Travas Independentes de Segurança Protegem Seu Computador
**O que acontece hoje:** Muitas ferramentas de agente apenas *pedem com educação para a IA* não apagar bancos de dados ou não ler suas senhas `.env` — enquanto entregam a ela um terminal sem restrições.
**O que acontece aqui:** Mesmo que uma IA dê um palpite ruim, **cinco travas independentes impostas pelo Rust e pelo macOS** barram na hora (bloqueando redirecionamentos secretos, destruição de produção/banco de dados, fugas de sandbox, vazamento de segredos e loops descontrolados), enquanto seus controles de **Pausar / Parar / Desfazer** permanecem instantâneos (`0 ms`).

![Animação de Cinco Travas Independentes de Segurança Protegem Seu Computador](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Cinco Promessas Simples Para Lembrar

1. **Nada toca o disco até você autorizar** — pré-visualize a lápis, confirme com segurança, desfaça quando quiser.
2. **Leituras rápidas, escritas travadas** — velocidade paralela sem condições de corrida.
3. **Zero markup em tokens, para sempre** — use qualquer um dos **65+ provedores de IA**, modelos locais gratuitos ou seus planos atuais.
4. **O cursor é sempre seu** — a automação de tela verifica duas vezes e cede o controle no instante em que você se move.
5. **Barreiras reais do sistema operacional, não pedidos educados** — a segurança é imposta em Rust compilado e Seatbelt do macOS.

<details>
<summary>📖 <b>Curioso(a) para saber como cada mecanismo se chama por baixo do capô? (Glossário Técnico Opcional)</b></summary>
<br/>

| Conceito em Linguagem Simples | Nome na Base de Código | Onde Fica |
| :--- | :--- | :--- |
| **Seu Seletor de Controle (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`../../src/domain/`](../../src/domain/) |
| **Folha de Rascunho a Lápis (`/vfs`, `/diff`)** | `SessionVfs` (camada em RAM com checagem de hash de linha de base antes do `/commit`) | [`../../src/infrastructure/`](../../src/infrastructure/) |
| **Desfazer de Máquina do Tempo (`/undo`, `/restore`)** | `REWIND` (cofre SHA-256 `WorkspaceSnapshotCas` + `ArenaAllocator` de 16-MiB) | [`../../src/infrastructure/`](../../src/infrastructure/) |
| **Visão Estrutural Antes de Editar** | `SPIDER` (ASTs de código, regras de importação, layout de UI e detecção de pop-ups) | [`../../src/plumbing/`](../../src/plumbing/) |
| **Memória Muscular de Longo Prazo e Fila Rápida** | `BROCCOLI` (memória de fluxo calibrada + `BroccoliJobQueue` durável de 4 heaps) | [`../../src/infrastructure/`](../../src/infrastructure/) |
| **Olhar Duas Vezes Antes e Depois de Clicar** | `Wrapper A` (hitbox/oclusão/concessão de desktop) + `Wrapper B` (prova de delta de estado) | [`../../src/core/`](../../src/core/) |
| **Guarda de Produção e Comandos Destrutivos** | `TITAN-FIREWALL` + Seatbelt `sandbox-exec` do macOS + HTTP `Policy::none()` | [`../../src/plumbing/`](../../src/plumbing/) |
| **Contexto Marcado e Troca de Backup `$0`** | Cache KV Rolante de 4 Pontos de Quebra + Dobramento por Histerese + Failover de Plano Autenticado | [`../../src/infrastructure/`](../../src/infrastructure/) |
| **Regras Limpas de Pastas em 5 Camadas** | Joyzoning de 5 Zonas (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`../../src/`](../../src/) |

</details>

---

## 🌍 Padrões da Indústria Hoje vs. Nossa Estratégia

Por que construir um novo motor do zero em Rust e Swift em vez de lançar mais uma extensão de navegador ou wrapper na nuvem? Porque **a estratégia subjacente muda tudo o que você vivencia — velocidade, preço, privacidade e confiabilidade.**

![Wrappers na Nuvem vs. Seu Próprio Hardware — Comparando pilhas inchadas de navegador com imposto da nuvem contra um cockpit nativo em Rust e Apple Silicon](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Como Nossa Estratégia de Produto e Engenharia Se Compara

| Pergunta do Dia a Dia | Padrão Típico da Indústria *(IDEs Electron por Assento e VMs de Agentes na Nuvem)* | Nossa Estratégia no `HEAV3NS-MICRO` | O Que Muda Para Você |
| :--- | :--- | :--- | :--- |
| **Onde roda?** | Editor Electron/Chromium pesado ou VMs remotas alugadas na nuvem | **Motor puro em Rust + cockpit nativo Swift/AppKit do macOS** na sua própria máquina | Inicialização instantânea, zero inchaço de RAM no navegador, funciona offline com modelos locais |
| **Como você paga?** | `$20–$49/assento/mês` mais limites opacos de crédito ou markups em tokens | **`$0` Classic para sempre** (VS Code + CLI), **`$8/mês` Mac Nativo**, **`$39/mês` fixo para 15 assentos**, **0% de markup em tokens** | Mantenha suas assinaturas de IA atuais; estúdios economizam até **`$6,552/ano`** |
| **E se a IA quebrar um arquivo?** | Edita direto no disco; depende de `git checkout` (bagunçado em pastas sujas ou sem Git) | **Prévia a lápis (`SessionVfs`) + snapshots SHA-256 `O(1)` de Máquina do Tempo (`REWIND`)** | Inspecione diffs antes de gravar no disco e reverta de forma limpa em qualquer lugar |
| **O que acontece em tarefas longas?** | Reenvia histórico inchado a cada turno (precipício de `$47`); trava em limites `402`/`429` | **Marcadores de memória em 4 pontos + dobramento por histerese + troca no meio do turno para backup `$0`** | Gasto modelado de tokens CUA multi-etapa de **`-94%`** e zero quedas no meio da tarefa |
| **Como ele clica em botões?** | Scripts lentos de `~8.5 s` disparando coordenadas cegas que brigam com seu mouse | **Visão nativa macOS de `13.45 ms` + dupla verificação + cessão instantânea ao humano** | Leitura de tela **`~600×` mais rápida** e zero loops cegos de cliques |
| **Como sua máquina é protegida?** | Avisos no prompt do sistema ("por favor não rode `rm -rf`") com acesso aberto ao shell | **5 travas físicas em Rust e macOS**: sandbox Seatbelt, `TITAN`, HTTP sem redirecionamento, limpeza de segredos, isolamento `--local-only` | Segurança nunca depende de torcer para um modelo de IA se comportar com educação |

---

## 💼 Duas Portas, Um Motor: Feito Para Desenvolvedores, Equipes e Stakeholders

Acreditamos que grandes ferramentas para desenvolvedores devem conquistar sua confiança **antes** de pedir um centavo — e nunca manter seu trabalho refém. Tanto nossa interface gratuita Classic quanto nosso cockpit Mac Nativo financiado por ofício executam o **mesmo motor Rust `HEAV3NS-MICRO`** e compartilham 100% do seu histórico, snapshots para desfazer e chaves.

| Plano | Interface | Preço | O Que Você Recebe |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Extensão VS Code + CLI Aberta | **`$0` para sempre** | Motor completo `HEAV3NS-MICRO` em Rust, `/diff` em rascunho a lápis, desfazer instantâneo `REWIND`, checagens estruturais de segurança, modelos gratuitos integrados, **0% de markup** em 65+ provedores. |
| **`Native` (`MEOWACC` Mac)** | Cockpit macOS Swift/AppKit Assinado | **`$8/mês` anual** (`$10/mês` mensal) | Tudo do Classic + velocidade nativa do macOS (zero Electron), 4 Pods de workspace simultâneos, **Enxames de Agentes** paralelos, **Auto-Review**, **Computer Use**, atualizações Sparkle. |
| **`Small Studio`** | Licença Corporativa Fixa (até 15 assentos) | **`$39/mês` anual** (`$49/mês` mensal) | Cockpit Mac Nativo para toda a sua equipe (**`$2.60/assento`** no limite), Radar de Enxame compartilhado, Equipes Especialistas, observabilidade de gastos e pacotes de auditoria. |
| **`Enterprise`** | Nativo para Toda a Organização (até 250 assentos) | **`$249/mês` anual** (`$299/mês` mensal) | Tudo do Small Studio (**`$1.00/assento`** no limite), governança air-gap `--local-only`, assentos somente leitura para auditoria Financeira e SLA prioritário. |

### Por Que o Preço É Tão Baixo (Economia Transparente de Ofício)

A maioria das IDEs de IA cobra `$20–$49/assento/mês` porque aluga VMs na nuvem ou paga queima de capital de risco. Como o **`HEAV3NS-MICRO` roda no seu próprio hardware** e nunca revende seus tokens (`$0` de custo de VM na nuvem, `$0` de revenda de tokens), **`$8/mês` anual (`$10/mês` mensal)** financia diretamente a notarização Apple Developer, a manutenção de 65 provedores e engenharia independente sem inchaço.

| Quem Você É | Pilha Mensal Com `HEAV3NS` | Pilha Típica de IDE de IA Por Assento | Você Economiza Todo Ano |
| :--- | :--- | :--- | :---: |
| **Dev Solo no VS Code / CLI** | **`$20/mês`** *(Seu plano de IA `$20` + Classic **`$0`**)* | `$40/mês` *(Plano de IA `$20` + IDE `$20`)* | **`$240 / ano`** |
| **Piloto Solo no Mac Nativo** | **`$28/mês`** *(Seu plano de IA `$20` + Native **`$8/mês`**)* | `$40/mês` *(Plano de IA `$20` + IDE/VM na nuvem `$20`)* | **`$144 / ano`** |
| **Startup de 5 Pessoas** | **`$39/mês`** *(Small Studio fixo · `$7.80/assento`)* | `$195/mês` *(`5 × $39/assento/mês`)* | **`$1,872 / ano`** |
| **Estúdio de Produto de 15 Pessoas** | **`$39/mês`** *(Small Studio fixo · `$2.60/assento`)* | `$585/mês` *(`15 × $39/assento/mês`)* | **`$6,552 / ano`** |

---

## 🗺️ Marcos Entregues e os Quatro Horizontes Pela Frente

Entregamos primeiro fundações de engenharia verificáveis — e compartilhamos nossa visão de longo prazo abertamente para que desenvolvedores, mantenedores e stakeholders saibam exatamente o que funciona **hoje** e para onde esta plataforma está **indo em seguida** (checklist detalhado em [`ROADMAP.md`](../../ROADMAP.md)).

![Entregue Hoje aos Quatro Horizontes Pela Frente — Cinco marcos de fundação verificados ascendendo por quatro portais de horizontes futuros](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Já Entregue e Verificado Hoje (`v0.1.0` → `v1.1.26`)

| Marco | Status | O Que Entregou aos Usuários |
| :--- | :---: | :--- |
| **1. Desfazer Seguro e Núcleo Reversível** | ✅ Ativo | Runtime puro em Rust, seletor de autonomia `Shift+Tab` de 5 paradas, prévias a lápis `/vfs`, desfazer `REWIND` SHA-256 `O(1)` e verificação offline sem chave (`--flight`). |
| **2. 65+ Modelos de IA com 0% de Markup** | ✅ Ativo | Suporte direto a OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, Ollama/vLLM local e ChatGPT OAuth PKCE puro em Rust — zero imposto de intermediário. |
| **3. Enxames Rápidos e Filas Resilientes** | ✅ Ativo | Agendamento de leitura paralela / escrita cercada (DAGs `3.65×` mais rápidos), fila de prioridade durável de 4 heaps (`66,805` jobs/s), logs CRC32 à prova de falha e contenção de segurança em 5 anéis. |
| **4. Cockpit Mac Nativo e Visão Rápida** | ✅ Ativo | Aplicativo desktop assinado em Swift/AppKit (`172` arquivos Swift nativos), Estúdio Multi-Bot, visão nativa de tela do macOS em `13.45 ms`, concessões de desktop entre processos e Substituição Humana instantânea. |
| **5. Guarda de Custo Inteligente e MCP (`v1.1.26`)** | ✅ Ativo | Marcadores de memória KV de 4 pontos de quebra, dobramento por histerese (`-94%` no custo CUA modelado), failover no meio do turno para backup `$0`, autocura de estouro emergencial e **29 ferramentas MCP nativas**. |

### Os Quatro Horizontes Pela Frente (Nosso Roadmap de Longo Prazo)

| Horizonte | Alvo | O Que Estamos Construindo Agora e Por Que Importa |
| :--- | :---: | :--- |
| **Horizonte I — Visão de Tela em Tempo Real a 60 Hz** | `v0.2.0` | Conectar diretamente aos framebuffers zero-copy de `ScreenCaptureKit` do macOS e aterramento óptico de glifos por hardware (`< 16.6 ms` de percepção à ação em tela cheia), além de federação MCP bidirecional completa para que qualquer ferramenta ou editor se conecte diretamente. |
| **Horizonte II — Bifurcações de Viagem no Tempo e Rastreio Código-para-Pixel** | `v0.3.0` | Ligar cada botão clicável na sua tela diretamente à linha exata de código-fonte que o desenhou — e permitir que agentes paralelos **ramifiquem 3 universos isolados de viagem no tempo**, testem correções concorrentes simultaneamente e mesclem apenas a vencedora verificada. |
| **Horizonte III — Habilidades Autoaprendidas e Verificação Vermelho-Azul** | `v0.4.0` | Transformar cada obstáculo difícil resolvido por um agente em uma habilidade reutilizável testada automaticamente e verificada contra falhas de segurança compartilhada entre seus projetos — e parear cada agente escritor de código com um testador adversarial independente antes de qualquer commit. |
| **Horizonte IV — Inteligência Híbrida Local + Fronteira** | `v1.0.0` | Executar percepção instantânea, aterramento de segurança e checagens rápidas no próprio Neural Engine do Apple Silicon do seu Mac a `$0`, reservando modelos de fronteira para grandes avanços arquiteturais — mantendo cada base de código saudável e soberana continuamente. |

---

## 📊 O Que Você Realmente Sente: Velocidade e Segurança Verificadas

Em vez de pedir que você confie em promessas de marketing, cada número abaixo é **medido diretamente em um notebook comum** usando comandos integrados com **zero chaves de API**:

![O Que Você Realmente Sente — Verificado no Seu Notebook: trabalho paralelo 3.65x mais rápido, visão nativa de tela de 13.45 ms, 0% de markup em 65+ provedores e 576/576 testes aprovados](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| O Que Você Sente no Dia a Dia | Medição Verificada (`v1.1.26`) | Como Verificar Você Mesmo |
| :--- | :--- | :--- |
| **Fluxos multi-etapa ágeis** | **`52 ms` vs `190 ms` (`3.65×` mais rápido)** com cadeia de auditoria 100% válida | `heav3ns-micro work-bench --items 6` |
| **Visão de tela quase instantânea** | **`13.45 ms` de observação AX estável** (`0.06 ms` na checagem em primeiro plano vs scripts de `~8.5 s`) | Integrado na ponte nativa macOS CUA |
| **Sobrecarga de segurança invisível** | **`5.49M` checagens de orçamento/s** · **`66,805` jobs na fila/s** · **`14,095` quadros duráveis de log/s** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Confiabilidade sólida como rocha** | **`576` testes Rust aprovados (`0` falhas)** · **`5/5` checagens de voo offline** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Zero apodrecimento arquitetural** | **`97.01%` de Estabilidade Soberana · `100.0%` Impecável** em `797` arquivos (`0` ciclos) | Verificado continuamente pelo nosso linter arquitetural |

---

## 🚀 Experimente em 30 Segundos (Sem Chaves de API)

### 1. Instale em 10 Segundos

| Como Você Quer Instalar | Comando | Ideal Para |
| :--- | :--- | :--- |
| **Instalador em Uma Linha** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Configuração mais rápida (`--app` também instala o app Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Atualizações gerenciadas no macOS e desinstalação limpa |
| **Compilar App Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Build desktop nativo Swift/AppKit assinado |
| **Cargo (A Partir do Código-Fonte)** | `cargo install --path .` | Desenvolvedores Rust, Linux e contribuidores |

### 2. Seus Primeiros 3 Comandos

| Passo | Objetivo | Comando | O Que Acontece |
| :---: | :--- | :--- | :--- |
| **1** | **Faça um test drive sem chaves** | `heav3ns-micro demo` | Guia você por rascunhos seguros a lápis, `/diff` e `/undo` instantâneo — sem conta nem chave de API |
| **2** | **Conecte qualquer IA que quiser** | `heav3ns-micro init` | Escolha entre **65+ provedores**, Ollama local (`$0`) ou entre com seu plano do ChatGPT |
| **3** | **Abra seu cockpit** | `heav3ns-micro` *(ou `cd native && swift run`)* | Inicia o cockpit interativo no terminal ou o aplicativo nativo Swift/AppKit do macOS |

### 3. Evolua no Seu Próprio Ritmo (Escada de Adoção em 4 Estágios)

```mermaid
flowchart LR
  S1["1. Experimente Offline (demo · --flight)"] --> S2["2. Apenas Observar (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Pré-visualizar e Desfazer (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Enxames e Controle de Tela (/legion · /spatial · mcp)"]
```

| Quando Você Quiser… | Pressione ou Digite | Pense Nisso Como… |
| :--- | :--- | :--- |
| **Mudar quanta liberdade a IA tem** | `Shift+Tab` ou `/mode` | Girar um dimmer de segurança de 5 posições |
| **Ver o uso exato de tokens antes de enviar** | `/context` ou `heav3ns-micro preview-request` | Conferir o medidor de combustível antes de decolar |
| **Revisar edições rascunhadas antes de salvar** | `/vfs`, `/diff`, `/commit` | Conferir seu esboço a lápis antes de passar a tinta |
| **Desfazer um turno instantaneamente** | `/undo` ou `/restore` | Apertar o botão de rebobinar da máquina do tempo |
| **Trocar modelos de IA no meio da conversa** | `/models` ou `heav3ns-micro providers` | Trocar os motores em pleno voo com 0% de markup |
| **Rodar ajudantes paralelos ou controle desktop** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Despachar uma equipe especialista ou mãos enluvadas |
| **Verificar saúde do sistema e liberar disco** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Fazer uma checagem pré-voo de 1 segundo |

---

## 🧰 Para Mantenedores: Arquitetura Limpa em 5 Minutos

Quer você queira auditar como o motor funciona ou enviar seu primeiro PR, a base de código (`552` módulos Rust + `172` módulos Swift) é organizada como uma **cozinha bem gerida**, onde cada estação tem uma função clara e nunca invade a faixa da outra:

```mermaid
flowchart TD
    UI["Salão · src/ui/ (50 Rust) e native/ (172 Swift) — CLI, App Nativo Mac, Stdio e MCP"]
    CORE["Chef Executivo · src/core/ (180 Rust) — Loop de Turnos, Escalonador Wavefront, Failover, Enxames e CUA"]
    DOMAIN["Livro de Receitas · src/domain/ (140 Rust) — Regras Puras, Tipos e Portas de Interface (0% E/S de Disco/Rede)"]
    INFRA["Fogão e Despensa · src/infrastructure/ (106 Rust) — HTTP, OAuth, Cofre de Desfazer, WAL de Fila e IPC macOS"]
    PLUMBING["Facas e Preparo · src/plumbing/ (74 Rust) — Parsers Sem Estado, Matemática, Seatbelt e Regras de Segurança"]

    UI -->|"comandos e intenção do usuário"| CORE
    CORE -->|"orquestra contratos puros"| DOMAIN
    INFRA -->|"implementa portas de domínio"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Mapa de 10 Segundos: "Onde Vai o Meu Código?"

```mermaid
flowchart LR
    New["Novo Código ou Correção"] --> Q1{"Matemática pura, parser<br/>ou regra de segurança?"}
    Q1 -- "Sim" --> P["src/plumbing/<br/>(sem estado, 0 imports ascendentes)"]
    Q1 -- "Não" --> Q2{"Tipo de dado puro ou<br/>contrato de interface (0% E/S)?"}
    Q2 -- "Sim" --> D["src/domain/<br/>(<= 3 structs por arquivo)"]
    Q2 -- "Não" --> Q3{"Disco, HTTP, OAuth,<br/>WAL ou IPC macOS?"}
    Q3 -- "Sim" --> I["src/infrastructure/<br/>(implementa porta de domínio)"]
    Q3 -- "Não" --> Q4{"Lógica de fluxo, cache,<br/>failover ou enxame?"}
    Q4 -- "Sim" --> C["src/core/<br/>(comunica via portas de domínio)"]
    Q4 -- "Não" --> U["src/ui/ ou native/<br/>(CLI · MCP · App Mac)"]
```

### 5 Exercícios Práticos Sem Chave (Verifique Cada Garantia Localmente)

| # | O Que Você Vai Provar | Comando Para Rodar | O Que Você Vai Ver |
| :---: | :--- | :--- | :--- |
| **1** | **Confiabilidade ponta a ponta offline** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: edições multi-etapa, autocura de argumentos inválidos, retentativa e cancelamento |
| **2** | **Rascunho a lápis seguro e desfazer instantâneo** | `heav3ns-micro demo` | Passo a passo guiado interativo de ferramentas, `/diff` e reversão com zero chaves de API |
| **3** | **Velocidade paralela 3.65× e segurança de auditoria** | `heav3ns-micro work-bench --items 6` | Wavefront de `52 ms` vs fila de espera de `190 ms` + recuperação de falhas (`auditChainHealthy: true`) |
| **4** | **Velocidade de fila e segurança em sub-microssegundos** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` enfileiramentos/s, `5.49M` ops de orçamento/s, `14,095` quadros duráveis CRC32 WAL/s |
| **5** | **Suíte completa unitária e adversarial em Rust** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** cobrindo cada anel de segurança, failover e recuperação de falhas |

### "Espera — Por Que Ele Me Parou?" (Decodificador Amigável de Barreiras)

| O Que Aconteceu | Por Que Parou (Protegendo Você) | Correção em 1 Passo |
| :--- | :--- | :--- |
| **Edição bloqueada no modo `Plan`** | `Plan` é o modo estrito de exploração "Olhe, Não Toque" | Pressione `Shift+Tab` para mudar para `Accept Edits` ou `Auto-Review` |
| **`.env` / `~/.ssh` / `~/.aws` bloqueado** | A guarda de segredos impede que credenciais privadas saiam da sua máquina | Inspecione arquivos secretos localmente você mesmo ou passe fixtures simulados |
| **Edição por "leitura desatualizada" rejeitada** | O arquivo mudou no disco desde a última leitura da IA (sem sobrescrever por cima!) | Deixe a IA reler o arquivo mais recente, ou rode `/undo` se for inesperado |
| **Caminho fora do projeto recusado** | A contenção impede fugas via `../` ou symlinks para fora do seu workspace | Mantenha os arquivos-alvo dentro da pasta ativa do workspace |
| **Clique na tela não relatou mudança** | A dupla verificação notou que a UI não respondeu (ex.: pop-up) | Feche a janela de diálogo bloqueadora ou deixe o agente se recuperar com segurança |

---

## 🧩 Formas Reais Como as Pessoas Adotam o `HEAV3NS-MICRO`

| Quem Está Adotando | Cenário do Dia a Dia | Melhor Forma de Rodar |
| :--- | :--- | :--- |
| **Construtores Solo e Indies** | Construir funcionalidades e refatorar rápido sem pagar `$20+/mês` por um wrapper Electron | `MEOWACC-VS` Classic (`$0` no VS Code) ou CLI `heav3ns-micro` |
| **Startups e Estúdios de Produto** | Equipar de 5 a 15 engenheiros com cockpits nativos rápidos e enxames paralelos em uma fatura fixa | `MEOWACC` Mac Nativo (`$39/mês` Small Studio para 15 assentos) |
| **QA e Automação Desktop** | Automatizar fluxos de navegador e macOS de forma confiável sem scripts frágeis de `8.5 s` | Mac Nativo CUA (visão de `13.45 ms`) ou `heav3ns-micro mcp` (`29` ferramentas) |
| **Equipes Security-First e Air-Gapped** | Rodar modelos locais (Ollama/vLLM) em código sensível com zero chamadas externas de rede | `heav3ns-micro --local-only --provider ollama` |
| **Mantenedores de Código Aberto** | Manter repositórios grandes limpos, previsíveis e acolhedores para quem contribui pela primeira vez | `cargo test --lib`, `heav3ns-micro --flight` e `heav3ns-micro doctor` |
| **Integradores de Ferramentas e Editores** | Embutir um motor de agente determinístico e em sandbox dentro de IDEs ou pipelines de CI existentes | `heav3ns-micro mcp` (JSON-RPC 2.0) ou `heav3ns-micro stdio` |

---

## Licença

Licenciado sob a **Apache License, Version 2.0**. Veja [`LICENSE`](../../LICENSE) para os termos completos.
