<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Controla la IA al teu propi ordinador, sense l'impost del núvol

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### La teva cabina quirúrgica nativa per a l'enginyeria de programari amb IA • `$0` per sempre a VS Code i CLI • 0% de recàrrec en tokens

[![Versió](https://img.shields.io/badge/Versi%C3%B3-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Proves verificades](https://img.shields.io/badge/Proves_verificades-576_superades-2ea44f.svg?style=flat-square)](#-el-que-notes-realment-velocitat-i-seguretat-verificades)
[![Arquitectura](https://img.shields.io/badge/Arquitectura-97.01%25_Sobirana-22d3ee.svg?style=flat-square)](#-per-a-mantenidors-arquitectura-neta-en-5-minuts)
[![Recàrrec de tokens](https://img.shields.io/badge/Rec%C3%A0rrec_de_tokens-0%25_per_sempre-ec4899.svg?style=flat-square)](#-dues-portes-un-sol-motor-creat-per-a-desenvolupadors-equips-i-responsables)
[![Llicència](https://img.shields.io/badge/Llic%C3%A8ncia-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>No has fet servir mai una cabina de programació amb IA? Comença aquí mateix.</b><br/>
  <b>HEAV3NS-MICRO</b> permet que la IA llegeixi el teu projecte, proposi canvis amb llapis abans de tocar els teus fitxers, desfaci qualsevol error amb un sol clic i fins i tot operi aplicacions d'escriptori amb seguretat — executant-se de forma nativa al <b>teu propi ordinador</b> amb <b>65+ proveïdors d'IA</b>, models locals gratuïts i el <b>pla de ChatGPT, Claude o Gemini que ja pagues</b>, amb un <b>0% de recàrrec per sempre</b>.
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

## 🧭 Comença pel que has vingut a fer

No cal que llegeixis aquesta pàgina com un manual. Salta directament al que t'interessa ara mateix:

| Qui ets / Què busques | Ves directament aquí | Temps necessari |
| :--- | :--- | :---: |
| **Nou als agents de programació amb IA** — *"Explica'm què fa això en un llenguatge senzill."* | [Per què ho hem creat (Missió i esperança)](#-la-nostra-missió-i-esperança-per-què-existeix-aquest-projecte) → [Mira 5 animacions en directe](#-mira-com-funciona-en-60-segons-sense-argot-tècnic) | 2 min |
| **Desenvolupador** — *"Vull provar-ho gratis sense claus d'API i veure com es compara."* | [Prova-ho en 30 segons](#-prova-ho-en-30-segons-sense-necessitat-de-claus-api) · [Estàndards de la indústria vs. la nostra estratègia](#-estàndards-actuals-de-la-indústria-vs-la-nostra-estratègia) | 1 min |
| **Fundador, responsable o inversor** — *"Ensenya'm els números de preus, la seguretat i el full de ruta."* | [Dues portes, un sol motor](#-dues-portes-un-sol-motor-creat-per-a-desenvolupadors-equips-i-responsables) · [Fites assolides i full de ruta en 4 horitzons](#-fites-assolides-i-els-quatre-horitzons-futurs) | 3 min |
| **Mantenidor o col·laborador** — *"Mostra'm com es manté net el codi i com executar les proves."* | [Laboratori de 5 minuts per a mantenidors](#-per-a-mantenidors-arquitectura-neta-en-5-minuts) · [Velocitat i seguretat verificades](#-el-que-notes-realment-velocitat-i-seguretat-verificades) | 5 min |

---

## 🎯 La nostra missió i esperança: per què existeix aquest projecte

> [!IMPORTANT]
> **La nostra missió:** Oferir a cada creador, equip i mantenidor de codi obert una **cabina ràpida, serena, reversible i controlada per l'usuari** per a l'enginyeria de programari autònoma — funcionant de forma nativa al teu propi maquinari, amb **zero inflor de navegador**, **zero recàrrecs en tokens** i **el criteri humà sempre al volant**.

### El problema que tothom nota avui

Els models d'IA han creuat una línia històrica: ara poden llegir repositoris sencers, escriure funcionalitats, corregir errors, executar proves i fer clic en aplicacions reals en qüestió de segons.

Tot i això, la majoria d'eines de programació amb IA encara t'obliguen a acceptar un compromís incòmode:
- **Pestanyes pesades de navegador** que devoren gigabytes de RAM mentre t'obliguen a vigilar els canvis línia per línia.
- **Doble facturació:** pagar `$20–$49/usuari/mes` per un embolcall d'editor *a sobre* del pla de ChatGPT, Claude o API que ja pagues — sovint amb recàrrecs ocults en tokens.
- **Ansietat silenciosa:** preguntar-te si la següent ordre de la IA sobreescriurà un fitxer sense desar, cremarà `$40` en un bucle accidental, farà clic al botó equivocat de la pantalla o llegirà els secrets del teu `.env`.

### Què esperem que arribi a ser aquest projecte

**`HEAV3NS-MICRO`** va néixer d'una convicció senzilla: **la intel·ligència de programari ha de pertànyer a qui construeix el programari, no a un intermediari llogat al núvol.**

Esperem que aquesta plataforma ajudi a crear una etapa de desenvolupament més serena i artesanal on:
1. **El teu ordinador sigui la base d'operacions.** Compilat en Rust pur i Swift/AppKit natiu per a macOS, tot s'executa localment al teu propi maquinari — ràpid, silenciós i fins i tot capaç de funcionar **100% fora de línia** amb models d'IA locals.
2. **Delegar amb ambició se senti completament segur.** Cada edició comença en llapis abans de tocar el disc, cada pas té un punt de restauració en un clic (fins i tot fora de Git) i cinc panys de seguretat físics separen qualsevol error de la IA de les teves dades privades.
3. **Les bones eines multipliquin el teu ofici en lloc de tancar-te.** Comença gratis per sempre dins de VS Code o del teu terminal (`MEOWACC-VS` Classic), connecta qualsevol dels **65+ proveïdors** o les teves subscripcions d'IA existents amb un **0% de recàrrec**, i fes el salt a la cabina nativa de Mac només quan vulguis velocitat multifinestra i eixams en paral·lel.

![Dues portes, un sol motor sobirà — Classic ($0 a VS Code) i Native Mac ($8/mo) convergint al nucli Rust de HEAV3NS-MICRO amb 65+ proveïdors al 0% de recàrrec](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Mira com funciona en 60 segons (sense argot tècnic)

Si no has fet servir mai un agent de programació autònom, oblida't dels tecnicismes. Tot el que fa `HEAV3NS-MICRO` es resumeix en **cinc idees quotidianes de seguretat i velocitat** que pots veure en moviment tot seguit.

![Bucle operatiu de la cabina quirúrgica — Selector de postura de 5 posicions, casset de retrocés SHA-256 Rewind i eixam de 4 pods dins l'aïllament Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Dibuixa primer en llapis. Desfés qualsevol cosa amb un clic.
**Què passa avui:** La majoria d'eines d'IA escriuen directament sobre els teus fitxers reals. Si alguna cosa surt malament en una carpeta desordenada (o una carpeta sense Git), desenredar el desastre depèn de tu.
**Què passa aquí:** Tu tries quanta llibertat té la IA (`Look Only`, `Ask First`, `Preview Edits` o `Auto-Pilot`). Els canvis s'esbossen primer en un **full de previsualització en llapis** perquè puguis revisar les diferències abans de desar — i una **instantània automàtica de màquina del temps** et permet rebobinar tant els fitxers com l'estat de la conversa amb un sol clic.

![Animació de dibuixar primer en llapis i desfer qualsevol cosa amb un clic](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Les tasques ràpides no esperen mai darrere de les lentes (`3.65×` més ràpid)
**Què passa avui:** Els agents senzills executen un pas darrere l'altre com un embús d'un sol carril — tres lectures ràpides de fitxers queden bloquejades darrere d'una edició lenta. O pitjor, bots en paral·lel editen el mateix fitxer alhora i el corrompen.
**Què passa aquí:** Les tasques de només lectura avancen per **carrils ràpids en paral·lel**, mentre que les edicions de fitxers fan cua ordenadament en un **únic carril d'escriptura bloquejat** — reduint la nostra prova multipàs en viu de `190 ms` a `52 ms` (**`3.65×` més ràpid**) amb zero col·lisions de fitxers.

![Animació de tasques ràpides que mai no esperen darrere de les lentes](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Mira dues vegades abans de fer clic — i conserva sempre el volant
**Què passa avui:** Els scripts típics d'automatització de pantalla fan captures lentes de `~8.5 s`, cliquen a cegues sobre coordenades antigues (prement finestres emergents per error) o es barallen amb tu pel control del teu propi ratolí.
**Què passa aquí:** La visió nativa de pantalla de macOS llegeix l'estructura real de la interfície en **`13.45 ms`**, comprova que un botó no estigui tapat per una finestra emergent *abans* de fer clic, verifica que el botó hagi canviat d'estat *després* de fer clic i **es posa en pausa a l'instant en què mous el ratolí o toques el teclat**.

![Animació de mirar dues vegades abans de fer clic i conservar sempre el volant](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. No paguis mai dues vegades pel mateix context — ni et quedis penjat a mitja tasca
**Què passa avui:** En tasques llargues, les eines d'IA reenvien pàgines senceres d'historial antic a cada torn — disparant la factura de tokens (cremada de `$47`) — i fallen per complet si una API arriba al límit de peticions o es queda sense crèdit.
**Què passa aquí:** Uns **marcadors de memòria** intel·ligents mantenen el context previ a la memòria cau (reduint el cost modelat d'agents de pantalla multipàs en un **`~94%`**). Si una API de pagament arriba al límit a meitat de tasca, un commutador automàtic redirigeix el flux sense talls cap a la teva **subscripció existent de ChatGPT/Claude a `$0`** o **Ollama local** perquè la tasca acabi sense perdre ni una sola frase.

![Animació de marcadors de memòria per no pagar dues vegades i commutació sense talls](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Cinc panys de seguretat independents protegeixen el teu ordinador
**Què passa avui:** Moltes eines d'agents es limiten a *demanar educadament a la IA* que no esborri bases de dades ni llegeixi les contrasenyes del teu `.env` — mentre li entreguen un terminal sense restriccions.
**Què passa aquí:** Encara que una IA s'equivoqui, **cinc panys independents aplicats per Rust i macOS** la frenen en sec (bloquejant redireccions secretes, esborrats de producció o bases de dades, fugues del sandbox, filtracions de secrets i bucles descontrolats) mentre els teus controls de **Pausa / Atura / Desfés** continuen sent instantanis (`0 ms`).

![Animació de cinc panys de seguretat independents que protegeixen el teu ordinador](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Cinc promeses senzilles per recordar

1. **Res no toca el disc fins que tu ho dius** — previsualitza en llapis, confirma amb seguretat i desfés en qualsevol moment.
2. **Lectures ràpides, escriptures bloquejades** — velocitat en paral·lel sense condicions de cursa.
3. **Zero recàrrec en tokens, per sempre** — fes servir qualsevol dels **65+ proveïdors d'IA**, models locals gratuïts o els teus plans actuals.
4. **El cursor és sempre teu** — l'automatització de pantalla comprova dues vegades i cedeix a l'instant en què et mous.
5. **Barreres reals del sistema operatiu, no instruccions educades** — la seguretat s'aplica en Rust compilat i Seatbelt de macOS.

<details>
<summary>📖 <b>Tens curiositat per saber com es diu cada mecanisme per dins? (Glossari tècnic opcional)</b></summary>
<br/>

| Concepte en llenguatge planer | Nom a la base de codi | On viu |
| :--- | :--- | :--- |
| **El teu selector de control (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Full de previsualització en llapis (`/vfs`, `/diff`)** | `SessionVfs` (capa en RAM amb comprovació de hash base abans de `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Desfer tipus màquina del temps (`/undo`, `/restore`)** | `REWIND` (caixa forta SHA-256 `WorkspaceSnapshotCas` + `ArenaAllocator` de 16 MiB) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Visió estructural abans d'editar** | `SPIDER` (AST de codi, regles d'importació, disposició d'UI i detecció de finestres emergents) | [`src/plumbing/`](../../src/plumbing/) |
| **Memòria muscular a llarg termini i cua ràpida** | `BROCCOLI` (memòria de fluxos calibrada + cua persistent de 4 heaps `BroccoliJobQueue`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Mirar dues vegades abans i després de clicar** | `Wrapper A` (àrea de clic/oclusió/cessió d'escriptori) + `Wrapper B` (prova de delta d'estat) | [`src/core/`](../../src/core/) |
| **Protector de producció i ordres destructives** | `TITAN-FIREWALL` + Seatbelt `sandbox-exec` de macOS + HTTP `Policy::none()` | [`src/plumbing/`](../../src/plumbing/) |
| **Context amb marcadors i canvi a còpia de `$0`** | Memòria cau KV rodant de 4 punts de ruptura + plegat per histèresi + commutació per pla d'autenticació | [`src/infrastructure/`](../../src/infrastructure/) |
| **Regles netes de carpetes en 5 capes** | Joyzoning de 5 zones (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Estàndards actuals de la indústria vs. la nostra estratègia

Per què construir un motor nou des de zero en Rust i Swift en lloc de llançar una altra extensió de navegador o embolcall al núvol? Perquè **l'estratègia subjacent ho canvia tot en la teva experiència: velocitat, preu, privacitat i fiabilitat.**

![Embolcalls al núvol vs. el teu propi silici — Comparació entre piles de navegador inflades amb impost al núvol i una cabina nativa en Rust i Apple Silicon](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Com es compara la nostra estratègia de producte i enginyeria

| Pregunta quotidiana | Estàndard típic de la indústria *(IDEs Electron per seient i MVs d'agents al núvol)* | La nostra estratègia a `HEAV3NS-MICRO` | Què canvia per a tu |
| :--- | :--- | :--- | :--- |
| **On s'executa?** | Editor Electron/Chromium pesat o MVs remotes llogades al núvol | **Motor en Rust pur + cabina nativa macOS Swift/AppKit** a la teva pròpia màquina | Arrencada instantània, zero inflor de RAM de navegador, funciona fora de línia amb models locals |
| **Com pagues?** | `$20–$49/usuari/mes` més límits opacs de crèdits o recàrrecs en tokens | **`$0` Classic per sempre** (VS Code + CLI), **`$8/mo` Native Mac**, **`$39/mo` tarifa plana fins a 15 seients**, **0% de recàrrec en tokens** | Conserva les teves subscripcions d'IA actuals; els estudis estalvien fins a **`$6,552/any`** |
| **Què passa si la IA trenca un fitxer?** | Edicions directes al disc; depèn de `git checkout` (complicat en carpetes brutes o sense Git) | **Previsualització en llapis (`SessionVfs`) + instantànies `O(1)` SHA-256 (`REWIND`)** | Inspecciona diferències abans d'escriure al disc i torna enrere netament a qualsevol lloc |
| **Què passa en tasques llargues?** | Reenvia tot l'historial inflat a cada torn (espadat de `$47`); falla amb límits `402`/`429` | **Marcadors de memòria de 4 punts + plegat per histèresi + canvi a còpia de `$0` a mig torn** | Despesa de tokens CUA multipàs modelada en **`-94%`** i zero caigudes a mitja tasca |
| **Com fa clic als botons?** | Scripts lents de `~8.5 s` disparant coordenades a cegues que es barallen amb el teu ratolí | **Visió de pantalla nativa macOS en `13.45 ms` + verificació doble + cessió instantània a l'humà** | Lectura de pantalla **`~600×` més ràpida** i zero bucles de clics a cegues |
| **Com es protegeix la teva màquina?** | Avisos al prompt de sistema ("si us plau, no executis `rm -rf`") amb accés obert al shell | **5 panys físics en Rust i macOS**: sandbox Seatbelt, `TITAN`, HTTP sense redireccions, neteja de secrets, aïllament `--local-only` | La seguretat no depèn mai d'esperar que un model d'IA es porti bé |

---

## 💼 Dues portes, un sol motor: creat per a desenvolupadors, equips i responsables

Creiem que les grans eines de desenvolupament s'han de guanyar la teva confiança **abans** de demanar-te ni un dòlar — i no retenir mai la teva feina com a ostatge. Tant la nostra superfície gratuïta Classic com la nostra cabina Native Mac finançada per ofici executen **exactament el mateix motor Rust `HEAV3NS-MICRO`** i comparteixen el 100% del teu historial, instantànies de desfer i claus.

| Pla | Superfície | Preu | Què inclou |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Extensió de VS Code + CLI oberta | **`$0` per sempre** | Motor Rust complet `HEAV3NS-MICRO`, esborranys en llapis `/diff`, desfer instantani `REWIND`, comprovacions estructurals de seguretat, models gratuïts integrats i **0% de recàrrec** en 65+ proveïdors. |
| **`Native` (`MEOWACC` Mac)** | Cabina macOS Swift/AppKit signada | **`$8/mo` anual** (`$10/mo` mensual) | Tot el que té Classic + velocitat nativa macOS (zero Electron), 4 Pods d'espai de treball concurrents, **Eixams d'agents** en paral·lel, **Auto-Review**, **Computer Use** i actualitzacions Sparkle. |
| **`Small Studio`** | Llicència plana d'organització (fins a 15 seients) | **`$39/mo` anual** (`$49/mo` mensual) | Cabina Native Mac per a tot el teu equip (**`$2.60/seient`** al límit), Radar d'eixams compartit, Equips d'especialistes, observabilitat de despesa i paquets d'auditoria. |
| **`Enterprise`** | Natiu per a tota l'organització (fins a 250 seients) | **`$249/mo` anual** (`$299/mo` mensual) | Tot el de Small Studio (**`$1.00/seient`** al límit), governança aïllada `--local-only`, seients d'auditor financer de només lectura i SLA prioritari. |

### Per què el preu és tan baix (economia transparent d'ofici)

La majoria d'IDEs d'IA cobren `$20–$49/seient/mes` perquè lloguen màquines virtuals al núvol o paguen ritmes de capital risc. Com que **`HEAV3NS-MICRO` s'executa al teu propi silici** i no revèn mai els teus tokens (`$0` de cost de MV al núvol, `$0` de revenda de tokens), **`$8/mo` anual (`$10/mo` mensual)** finança directament la notarització d'Apple Developer, el manteniment dels 65 proveïdors i l'enginyeria independent sense inflor.

| Qui ets | Despesa mensual amb `HEAV3NS` | Pila típica d'IDE d'IA per seient | Estalvi anual |
| :--- | :--- | :--- | :---: |
| **Desenvolupador en solitari a VS Code / CLI** | **`$20/mo`** *(El teu pla d'IA `$20` + Classic **`$0`**)* | `$40/mo` *(Pla d'IA `$20` + IDE `$20`)* | **`$240 / any`** |
| **Pilot en solitari a Native Mac** | **`$28/mo`** *(El teu pla d'IA `$20` + Native **`$8/mo`**)* | `$40/mo` *(Pla d'IA `$20` + IDE/MV núvol `$20`)* | **`$144 / any`** |
| **Equip startup de 5 persones** | **`$39/mo`** *(Small Studio pla · `$7.80/seient`)* | `$195/mo` *(`5 × $39/seient/mes`)* | **`$1,872 / any`** |
| **Estudi de producte de 15 persones** | **`$39/mo`** *(Small Studio pla · `$2.60/seient`)* | `$585/mo` *(`15 × $39/seient/mes`)* | **`$6,552 / any`** |

---

## 🗺️ Fites assolides i els quatre horitzons futurs

Publiquem primer bases d'enginyeria verificables — i compartim obertament la nostra visió a llarg termini perquè desenvolupadors, mantenidors i responsables sàpiguen exactament què funciona **avui** i cap on **avança** aquesta plataforma (llista detallada a [`ROADMAP.md`](../../ROADMAP.md)).

![Del que s'ha lliurat avui als quatre horitzons futurs — Cinc fites base verificades pujant per quatre portals d'horitzó futur](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Ja lliurat i verificat avui (`v0.1.0` → `v1.1.26`)

| Fita | Estat | Què ha aportat als usuaris |
| :--- | :---: | :--- |
| **1. Desfer segur i nucli reversible** | ✅ Actiu | Temps d'execució en Rust pur, selector d'autonomia de 5 posicions `Shift+Tab`, previsualitzacions en llapis `/vfs`, desfer `REWIND` `O(1)` SHA-256 i verificació fora de línia sense claus (`--flight`). |
| **2. 65+ models d'IA al 0% de recàrrec** | ✅ Actiu | Suport directe per a OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, Ollama/vLLM locals i OAuth PKCE de ChatGPT en Rust pur — zero impost d'intermediari. |
| **3. Eixams ràpids i cues resilients** | ✅ Actiu | Planificació de lectures en paral·lel / escriptures tancades (DAGs `3.65×` més ràpids), cua de prioritat persistent de 4 heaps (`66,805` tasques/s), registres CRC32 a prova de fallades i contenció de seguretat en 5 anells. |
| **4. Cabina nativa de Mac i visió ràpida** | ✅ Actiu | Aplicació d'escriptori Swift/AppKit signada (`172` fitxers Swift natius), estudi Multi-Bot, visió de pantalla nativa macOS en `13.45 ms`, concessions d'escriptori entre processos i presa de control humana instantània. |
| **5. Control intel·ligent de costos i MCP (`v1.1.26`)** | ✅ Actiu | Marcadors de memòria KV de 4 punts, plegat per histèresi (`-94%` de cost CUA modelat), commutació a còpia de `$0` a mig torn, autorecuperació d'emergència per desbordament i **29 eines MCP natives**. |

### Els quatre horitzons futurs (el nostre full de ruta a llarg termini)

| Horitzó | Objectiu | Què estem construint tot seguit i per què importa |
| :--- | :---: | :--- |
| **Horitzó I — Visió de pantalla en temps real a 60 Hz** | `v0.2.0` | Connectar directament amb buffers de fotogrames zero-còpia `ScreenCaptureKit` de macOS i ancoratge òptic de glifs per maquinari (`< 16.6 ms` de percepció a acció a pantalla completa), més federació MCP bidireccional completa perquè qualsevol eina o editor s'hi connecti al moment. |
| **Horitzó II — Bifurcacions en el temps i traçabilitat codi-a-píxel** | `v0.3.0` | Enllaçar cada botó clicable de la pantalla directament amb la línia exacta de codi font que el va dibuixar — i deixar que agents en paral·lel **bifurquin 3 universos aïllats de viatge en el temps**, provin solucions rivals simultàniament i fusionin només la guanyadora verificada. |
| **Horitzó III — Habilitats autoaprenents i verificació vermell-blau** | `v0.4.0` | Convertir cada obstacle difícil que resol un agent en una habilitat reutilitzable, provada automàticament i auditada en seguretat per a tots els teus projectes — i emparellar cada agent que escriu codi amb un provador adversari independent abans de confirmar res. |
| **Horitzó IV — Intel·ligència híbrida local + frontera** | `v1.0.0` | Executar percepció instantània, ancoratge de seguretat i comprovacions ràpides al Neural Engine d'Apple Silicon del teu Mac a `$0`, reservant els models de frontera per als grans salts arquitectònics — mantenint cada base de codi sana i sobirana de manera contínua. |

---

## 📊 El que notes realment: velocitat i seguretat verificades

En lloc de demanar-te que confiïs en promeses de màrqueting, cada número següent s'ha **mesurat directament en un portàtil estàndard** amb ordres integrades i **zero claus d'API**:

![El que notes realment — Verificat al teu portàtil: treball en paral·lel 3.65x més ràpid, visió nativa de pantalla en 13.45 ms, 0% de recàrrec en 65+ proveïdors i 576/576 proves superades](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Què notes en el dia a dia | Mesura verificada (`v1.1.26`) | Com verificar-ho tu mateix |
| :--- | :--- | :--- |
| **Fluxos multipàs àgils** | **`52 ms` vs `190 ms` (`3.65×` més ràpid)** amb cadena d'auditoria 100% vàlida | `heav3ns-micro work-bench --items 6` |
| **Visió de pantalla gairebé instantània** | **`13.45 ms` d'observació AX estable** (`0.06 ms` comprovació en primer pla vs scripts de `~8.5 s`) | Integrat al pont CUA natiu de macOS |
| **Sobrecàrrega de seguretat invisible** | **`5.49M` comprovacions de pressupost/s** · **`66,805` tasques de cua/s** · **`14,095` trames de registre duradores/s** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Fiabilitat sòlida com una roca** | **`576` proves Rust superades (`0` fallades)** · **`5/5` comprovacions de vol fora de línia** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Zero degradació arquitectònica** | **`97.01%` d'estabilitat sobirana · `100.0%` impecable** en `797` fitxers (`0` cicles) | Verificat contínuament pel nostre linter arquitectònic |

---

## 🚀 Prova-ho en 30 segons (sense necessitat de claus API)

### 1. Instal·la en 10 segons

| Com vols instal·lar | Ordre | Ideal per a |
| :--- | :--- | :--- |
| **Instal·lador en una línia** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Configuració més ràpida (`--app` també instal·la l'app de Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Actualitzacions gestionades a macOS i desinstal·lació neta |
| **Compilar app de Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Compilació d'escriptori nativa Swift/AppKit signada |
| **Cargo (des del codi font)** | `cargo install --path .` | Desenvolupadors Rust, Linux i col·laboradors |

### 2. Les teves 3 primeres ordres

| Pas | Objectiu | Ordre | Què passa |
| :---: | :--- | :--- | :--- |
| **1** | **Fes una prova sense clau** | `heav3ns-micro demo` | Et guia pels esborranys segurs en llapis, `/diff` i `/undo` instantani — no cal cap compte ni clau d'API |
| **2** | **Connecta qualsevol IA que vulguis** | `heav3ns-micro init` | Tria entre **65+ proveïdors**, Ollama local (`$0`), o inicia sessió amb el teu pla de ChatGPT |
| **3** | **Obre la teva cabina** | `heav3ns-micro` *(o `cd native && swift run`)* | Obre la cabina interactiva de terminal o l'app nativa Swift/AppKit de macOS |

### 3. Creix al teu propi ritme (escala d'adopció en 4 etapes)

```mermaid
flowchart LR
  S1["1. Prova fora de línia (demo · --flight)"] --> S2["2. Només mirar (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Previsualitza i desfés (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Eixams i control de pantalla (/legion · /spatial · mcp)"]
```

| Quan vulguis… | Prem o escriu | Pensa-hi com… |
| :--- | :--- | :--- |
| **Canviar quanta llibertat té la IA** | `Shift+Tab` o `/mode` | Girar un regulador de seguretat de 5 posicions |
| **Veure l'ús exacte de tokens abans d'enviar** | `/context` o `heav3ns-micro preview-request` | Mirar l'indicador de combustible abans d'enlairar-se |
| **Revisar els canvis esbossats abans de desar** | `/vfs`, `/diff`, `/commit` | Revisar el dibuix a llapis abans de passar-lo a tinta |
| **Desfer un torn a l'instant** | `/undo` o `/restore` | Prémer el botó de rebobinar de la màquina del temps |
| **Canviar de model d'IA a mitja conversa** | `/models` o `heav3ns-micro providers` | Canviar de motors en ple vol al 0% de recàrrec |
| **Executar ajudants en paral·lel o control d'escriptori** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Enviar un equip d'especialistes o mans amb guants |
| **Comprovar la salut del sistema i alliberar disc** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Fer una revisió prèvia al vol en 1 segon |

---

## 🧰 Per a mantenidors: arquitectura neta en 5 minuts

Tant si vols auditar com funciona el motor com si vols enviar el teu primer PR, la base de codi (`552` mòduls Rust + `172` mòduls Swift) està organitzada com una **cuina ben dirigida** on cada estació té una sola feina clara i mai no envaeix el carril d'una altra estació:

```mermaid
flowchart TD
    UI["Sala · src/ui/ (50 Rust) i native/ (172 Swift) — CLI, App nativa de Mac, Stdio i MCP"]
    CORE["Xef en cap · src/core/ (180 Rust) — Bucle de torn, planificador wavefront, commutació per fallada, eixams i CUA"]
    DOMAIN["Llibre de receptes · src/domain/ (140 Rust) — Regles pures, tipus i ports d'interfície (0% E/S de disc/xarxa)"]
    INFRA["Fogons i rebost · src/infrastructure/ (106 Rust) — HTTP, OAuth, caixa forta de desfer, cua WAL i IPC de macOS"]
    PLUMBING["Ganivets i preparació · src/plumbing/ (74 Rust) — Analitzadors sense estat, matemàtiques, Seatbelt i regles de seguretat"]

    UI -->|"ordres i intenció de l'usuari"| CORE
    CORE -->|"orquestra contractes purs"| DOMAIN
    INFRA -->|"implementa ports de domini"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Mapa de 10 segons «On va el meu codi?»

```mermaid
flowchart LR
    New["Codi nou o correcció"] --> Q1{"Matemàtiques pures, analitzador<br/>o regla de seguretat?"}
    Q1 -- "Sí" --> P["src/plumbing/<br/>(sense estat, 0 importacions cap amunt)"]
    Q1 -- "No" --> Q2{"Tipus de dada pur o<br/>contracte d'interfície (0% E/S)?"}
    Q2 -- "Sí" --> D["src/domain/<br/>(<= 3 estructures per fitxer)"]
    Q2 -- "No" --> Q3{"Disc, HTTP, OAuth,<br/>WAL o IPC de macOS?"}
    Q3 -- "Sí" --> I["src/infrastructure/<br/>(implementa un port de domini)"]
    Q3 -- "No" --> Q4{"Flux de treball, memòria cau,<br/>commutació per fallada o lògica d'eixam?"}
    Q4 -- "Sí" --> C["src/core/<br/>(parla a través de ports de domini)"]
    Q4 -- "No" --> U["src/ui/ o native/<br/>(CLI · MCP · App de Mac)"]
```

### 5 exercicis pràctics sense clau (verifica cada garantia localment)

| # | Què demostraràs | Ordre a executar | Què veuràs |
| :---: | :--- | :--- | :--- |
| **1** | **Fiabilitat extrem-a-extrem fora de línia** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: edicions multipàs, autorecuperació d'arguments erronis, reintents i cancel·lació |
| **2** | **Esborrany segur en llapis i desfer instantani** | `heav3ns-micro demo` | Recorregut interactiu guiat per les eines, `/diff` i reversió amb zero claus d'API |
| **3** | **Velocitat en paral·lel 3.65× + seguretat d'auditoria** | `heav3ns-micro work-bench --items 6` | `52 ms` wavefront vs `190 ms` cua d'espera + recuperació d'errors (`auditChainHealthy: true`) |
| **4** | **Seguretat i velocitat de cua submicrosegon** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` encuaments/s, `5.49M` ops de pressupost/s, `14,095` trames WAL CRC32 duradores/s |
| **5** | **Suite completa de proves unitàries i adversarials en Rust** | `cargo test --lib --quiet` | **`576 superades, 0 fallades`** cobrint tots els anells de seguretat, commutació per fallada i recuperació de caigudes |

### «Espera — per què m'ha aturat?» (Descodificador amigable de barreres)

| Què ha passat | Per què s'ha aturat (protegint-te) | Solució en 1 pas |
| :--- | :--- | :--- |
| **Edició bloquejada en mode `Plan`** | `Plan` és el mode estricte d'exploració «Mirar, no tocar» | Prem `Shift+Tab` per canviar a `Accept Edits` o `Auto-Review` |
| **`.env` / `~/.ssh` / `~/.aws` bloquejats** | El protector de secrets evita que credencials privades surtin de la teva màquina | Inspecciona els fitxers secrets localment tu mateix o passa dades simulades |
| **Edició rebutjada per «lectura caducada»** | El fitxer ha canviat al disc des de l'última lectura de la IA (sense trepitjar feina!) | Deixa que la IA torni a llegir el fitxer actualitzat o executa `/undo` si és inesperat |
| **Camí fora del projecte rebutjat** | La contenció impedeix escapades `../` o per enllaços simbòlics fora del teu espai de treball | Mantingues els fitxers objectiu dins la carpeta activa del teu espai de treball |
| **El clic a la pantalla ha informat sense canvis** | La doble verificació ha detectat que la interfície no ha respost (p. ex. finestra emergent) | Tanca el diàleg bloquejant o deixa que l'agent es recuperi netament |

---

## 🧩 Formes reals en què s'adopta `HEAV3NS-MICRO`

| Qui l'adopta | Escenari quotidià | Millor manera d'executar-lo |
| :--- | :--- | :--- |
| **Creadors en solitari i independents** | Desenvolupar funcionalitats i refactoritzar ràpid sense pagar `$20+/mes` per un embolcall Electron | `MEOWACC-VS` Classic (`$0` a VS Code) o CLI `heav3ns-micro` |
| **Startups i estudis de producte** | Equipar 5–15 enginyers amb cabines natives ràpides i eixams en paral·lel amb una sola factura plana | `MEOWACC` Native Mac (`$39/mo` Small Studio per a 15 seients) |
| **QA i automatització d'escriptori** | Automatitzar fluxos de navegador i macOS de manera fiable sense scripts inestables de `8.5 s` | CUA de Native Mac (visió de `13.45 ms`) o `heav3ns-micro mcp` (`29` eines) |
| **Equips centrats en seguretat i aïllats** | Executar models locals (Ollama/vLLM) en codi sensible amb zero trucades de xarxa externes | `heav3ns-micro --local-only --provider ollama` |
| **Mantenidors de codi obert** | Mantenir repositoris grans nets, predictibles i acollidors per a qui col·labora per primer cop | `cargo test --lib`, `heav3ns-micro --flight` i `heav3ns-micro doctor` |
| **Integradors d'eines i editors** | Incrustar un motor d'agents determinista i aïllat dins d'IDEs existents o pipelines de CI | `heav3ns-micro mcp` (JSON-RPC 2.0) o `heav3ns-micro stdio` |

---

## Llicència

Sota llicència **Apache License, Version 2.0**. Consulta [`LICENSE`](../../LICENSE) per als termes complets.
