<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Steuern Sie KI auf Ihrem eigenen Computer, ganz ohne Cloud-Aufschlag

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Ihr natives chirurgisches Cockpit für KI-gestützte Softwareentwicklung • `$0` für immer in VS Code & CLI • 0% Token-Aufschlag

[![Release](https://img.shields.io/badge/Release-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Verifizierte Tests](https://img.shields.io/badge/Verifizierte_Tests-576_Bestanden-2ea44f.svg?style=flat-square)](#-was-sie-tatsächlich-spüren-verifizierte-geschwindigkeit-und-sicherheit)
[![Architektur](https://img.shields.io/badge/Architektur-97.01%25_Souver%C3%A4n-22d3ee.svg?style=flat-square)](#-für-maintainer-saubere-architektur-in-5-minuten)
[![Token-Aufschlag](https://img.shields.io/badge/Token--Aufschlag-0%25_F%C3%BCr_Immer-ec4899.svg?style=flat-square)](#-zwei-türen-ein-motor-gebaut-für-entwickler-teams-und-stakeholder)
[![Lizenz](https://img.shields.io/badge/Lizenz-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Noch nie ein KI-Coding-Cockpit genutzt? Starten Sie genau hier.</b><br/>
  Mit <b>HEAV3NS-MICRO</b> liest die KI Ihr Projekt, schlägt Änderungen zunächst mit Bleistift vor, bevor Ihre Dateien berührt werden, macht jeden Fehler mit einem Klick rückgängig und bedient sogar Desktop-Apps sicher — nativ auf <b>Ihrem eigenen Computer</b> über <b>65+ KI-Anbieter</b>, kostenlose lokale Modelle und das <b>ChatGPT-, Claude- oder Gemini-Abo, für das Sie ohnehin schon bezahlen</b>, mit <b>0% Aufschlag für immer</b>.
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

## 🧭 Starten Sie genau dort, wo Sie möchten

Sie müssen diese Seite nicht wie ein Handbuch von vorn bis hinten lesen. Springen Sie direkt zu dem Punkt, der für Sie jetzt zählt:

| Wer Sie sind / Was Sie möchten | Direkt hierhin springen | Zeitaufwand |
| :--- | :--- | :---: |
| **Komplett neu bei KI-Coding-Agenten** — *„Erklär mir in klarem Deutsch, was das macht.“* | [Warum wir das gebaut haben (Mission & Hoffnung)](#-unsere-mission-und-hoffnung-warum-es-dieses-projekt-gibt) → [5 Live-Animationen ansehen](#-so-funktioniert-es-in-60-sekunden-ganz-ohne-fachjargon) | 2 Min. |
| **Entwickler** — *„Lass mich das kostenlos ohne API-Schlüssel testen und vergleichen.“* | [In 30 Sekunden ausprobieren](#-in-30-sekunden-ausprobieren-ohne-api-schlüssel) · [Industriestandards vs. unsere Strategie](#-heutige-industriestandards-im-vergleich-zu-unserer-strategie) | 1 Min. |
| **Gründer, Manager oder Stakeholder** — *„Zeig mir Preisrechnung, Sicherheit und Roadmap.“* | [Zwei Türen, ein Motor](#-zwei-türen-ein-motor-gebaut-für-entwickler-teams-und-stakeholder) · [Meilensteine & 4-Horizonte-Roadmap](#-erreichte-meilensteine-und-die-vier-horizonte-vor-uns) | 3 Min. |
| **Maintainer oder Mitwirkender** — *„Zeig mir, wie die Codebasis sauber bleibt und wie Tests laufen.“* | [5-Minuten-Labor für Maintainer](#-für-maintainer-saubere-architektur-in-5-minuten) · [Verifizierte Geschwindigkeit & Sicherheit](#-was-sie-tatsächlich-spüren-verifizierte-geschwindigkeit-und-sicherheit) | 5 Min. |

---

## 🎯 Unsere Mission und Hoffnung: Warum es dieses Projekt gibt

> [!IMPORTANT]
> **Unsere Mission:** Jedem Entwickler, jedem Team und jedem Open-Source-Maintainer ein **schnelles, ruhiges, vollständig umkehrbares und selbstbestimmtes Cockpit** für autonome Softwareentwicklung zu geben — nativ auf der eigenen Hardware, mit **null Browser-Ballast**, **null Token-Aufschlägen** und **menschlicher Urteilskraft jederzeit am Steuer**.

### Das Problem, das heute jeder spürt

KI-Modelle haben eine historische Grenze überschritten: Sie können heute ganze Repositories lesen, Funktionen schreiben, Fehler beheben, Tests ausführen und in Sekunden durch echte Anwendungen klicken.

Dennoch zwingen die meisten KI-Coding-Tools Sie noch immer in einen unangenehmen Kompromiss:
- **Schwere Browser-Tabs**, die Gigabyte an RAM verschlingen, während Sie jede Änderung Zeile für Zeile beaufsichtigen müssen.
- **Doppelte Abrechnung:** Sie zahlen `$20–$49/Platz/Monat` für einen Editor-Wrapper *zusätzlich* zu dem ChatGPT-, Claude- oder API-Tarif, den Sie bereits bezahlen — oft inklusive versteckter Token-Aufschläge.
- **Stille Sorge:** Sie fragen sich ständig, ob der nächste Befehl der KI eine ungespeicherte Datei überschreibt, in einer versehentlichen Endlosschleife `$40` verbrennt, auf dem Bildschirm den falschen Button klickt oder Ihre `.env`-Geheimnisse ausliest.

### Was dieses Projekt bewirken soll

**`HEAV3NS-MICRO`** entstand aus einer einfachen Überzeugung: **Software-Intelligenz sollte den Menschen gehören, die die Software bauen — nicht einem gemieteten Cloud-Zwischenhändler.**

Wir hoffen, dass diese Plattform eine ruhigere, handwerklich präzisere Ära des Entwickelns mitgestaltet, in der:
1. **Ihr Computer die Heimatbasis bleibt.** Kompiliert in reinem Rust und nativem macOS Swift/AppKit läuft alles lokal auf Ihrer eigenen Hardware — schnell, leise und mit lokalen KI-Modellen sogar **100 % offline**.
2. **Mutiges Delegieren sich völlig sicher anfühlt.** Jede Änderung entsteht zuerst wie mit Bleistift auf einer Vorschau-Folie, bevor sie die Festplatte erreicht, jeder Schritt besitzt einen Ein-Klick-Wiederherstellungspunkt (auch außerhalb von Git), und fünf physische Sicherheitsriegel stehen zwischen einem KI-Fehler und Ihren privaten Daten.
3. **Großartige Werkzeuge Ihr Handwerk stärken, statt Sie einzusperren.** Starten Sie dauerhaft kostenlos in VS Code oder im Terminal (`MEOWACC-VS` Classic), binden Sie beliebige **65+ Anbieter** oder Ihre bestehenden KI-Abos mit **0% Aufschlag** ein und wechseln Sie erst dann zum nativen Mac-Cockpit, wenn Sie Multi-Fenster-Geschwindigkeit und parallele Schwärme möchten.

![Zwei Türen, ein souveräner Motor — Classic ($0 in VS Code) und Native Mac ($8/mo) laufen gemeinsam auf dem HEAV3NS-MICRO Rust-Kern über 65+ Anbieter mit 0% Aufschlag](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 So funktioniert es in 60 Sekunden (ganz ohne Fachjargon)

Falls Sie noch nie einen autonomen Coding-Agenten genutzt haben, vergessen Sie alle technischen Schlagworte. Alles, was `HEAV3NS-MICRO` tut, lässt sich auf **fünf alltagstaugliche Sicherheits- und Geschwindigkeitsideen** herunterbrechen, die Sie unten direkt in Aktion sehen können.

![Chirurgische Cockpit-Betriebsschleife — 5-stufiger Autonomie-Wahlschalter, SHA-256-REWIND-Kassette und 4-Pod-Schwarm innerhalb der Seatbelt-Abschirmung](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Erst mit Bleistift skizzieren. Alles mit einem Klick rückgängig machen.
**Was heute passiert:** Die meisten KI-Tools schreiben direkt über Ihre echten Dateien. Wenn in einem unordentlichen Ordner (oder einem Ordner ohne Git) etwas schiefgeht, müssen Sie den Schaden selbst entwirren.
**Was hier passiert:** Sie wählen selbst, wie viel Freiheit die KI erhält (`Nur ansehen`, `Erst fragen`, `Änderungen vorschauen` oder `Autopilot`). Änderungen werden zuerst auf einem **Bleistift-Entwurfsblatt** vorbereitet, damit Sie das Diff vor dem Speichern prüfen können — und ein automatischer **Zeitmaschinen-Snapshot** spult sowohl Dateien als auch den Gesprächszustand mit einem Klick zurück.

![Animation: Erst mit Bleistift skizzieren und alles mit einem Klick rückgängig machen](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Schnelle Aufgaben warten nie hinter langsamen (`3.65×` schneller)
**Was heute passiert:** Naive Agenten arbeiten Schritt für Schritt wie in einem einspurigen Stau — drei schnelle Dateizugriffe stehen hinter einer langsamen Bearbeitung fest. Oder noch schlimmer: Parallele Bots bearbeiten dieselbe Datei gleichzeitig und beschädigen sie.
**Was hier passiert:** Leseaufgaben rasen über **parallele Überholspuren**, während Dateibearbeitungen sauber in einer **einzelnen verriegelten Schreibspur** anstehen — das verkürzt unseren Live-Benchmark mit mehreren Schritten von `190 ms` auf `52 ms` (**`3.65×` schneller**) bei null Dateikollisionen.

![Animation: Schnelle Aufgaben warten nie hinter langsamen](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Zweimal hinsehen vor dem Klicken — und Sie behalten immer das Lenkrad
**Was heute passiert:** Typische Bildschirm-Automatisierungsskripte machen träge `~8.5 s`-Screenshots, klicken blind auf veraltete Koordinaten (und treffen versehentlich Pop-ups) oder kämpfen mit Ihnen um die Kontrolle über Ihre eigene Maus.
**Was hier passiert:** Die native macOS-Bildschirmerkennung liest die Live-UI-Struktur in **`13.45 ms`**, prüft *vor* dem Klick, ob ein Button durch ein Pop-up verdeckt ist, verifiziert *nach* dem Klick, dass sich der Zustand tatsächlich geändert hat, und **pausiert in genau dem Moment, in dem Sie Ihre Maus oder Tastatur berühren**.

![Animation: Zweimal hinsehen vor dem Klicken und jederzeit das Lenkrad behalten](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Nie zweimal für denselben Kontext zahlen — nie mitten in der Aufgabe abstürzen
**Was heute passiert:** Bei langen Aufgaben senden KI-Tools seitenweise alten Verlauf bei jedem einzelnen Zug erneut — die Token-Rechnungen schießen in die Höhe (`$47`-Absturz) — und brechen komplett ab, sobald eine API ein Rate-Limit erreicht oder das Guthaben ausgeht.
**Was hier passiert:** Intelligente **Speicher-Lesezeichen** halten bisherigen Kontext zwischengespeichert (wodurch modellierte Mehr-Schritt-Kosten von Screen-Agenten um **`~94%`** sinken). Stößt eine kostenpflichtige API mitten in einer Aufgabe an ein Limit, leitet ein automatischer Umschalter nahtlos auf Ihr **`$0`-Bestandsabo von ChatGPT/Claude** oder auf **lokales Ollama** um, sodass Ihre Aufgabe ohne einen verlorenen Satz zu Ende läuft.

![Animation: Nie zweimal für Kontext zahlen und nie mitten in der Aufgabe abstürzen](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Fünf unabhängige Sicherheitsriegel schützen Ihren Computer
**Was heute passiert:** Viele Agenten-Tools *bitten die KI einfach höflich*, keine Datenbanken zu löschen oder keine `.env`-Passwörter zu lesen — geben ihr aber gleichzeitig ein uneingeschränktes Terminal in die Hand.
**Was hier passiert:** Selbst wenn eine KI falsch rät, wehren **fünf unabhängige, von Rust und macOS erzwungene Riegel** sie kalt ab (sie blockieren geheime Weiterleitungen, Produktions-/Datenbank-Löschungen, Sandbox-Ausbrüche, Geheimnis-Leaks und Endlosschleifen), während Ihre **Pause / Stopp / Rückgängig**-Steuerung jederzeit sofort (`0 ms`) reagiert.

![Animation: Fünf unabhängige Sicherheitsriegel schützen Ihren Computer](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Fünf einfache Versprechen zum Merken

1. **Nichts berührt die Festplatte ohne Ihr Ja** — im Bleistift-Entwurf prüfen, sicher übernehmen, jederzeit zurückspulen.
2. **Schnelles Lesen, verriegeltes Schreiben** — parallele Geschwindigkeit ohne Wettlaufbedingungen.
3. **Null Token-Aufschlag, für immer** — nutzen Sie beliebige **65+ KI-Anbieter**, kostenlose lokale Modelle oder Ihre vorhandenen Tarife.
4. **Der Mauszeiger gehört immer Ihnen** — Bildschirm-Automatisierung prüft doppelt und weicht sofort zurück, wenn Sie sich bewegen.
5. **Echte OS-Schutzplanken statt höflicher Prompts** — Sicherheit wird in kompiliertem Rust und macOS Seatbelt erzwungen.

<details>
<summary>📖 <b>Neugierig, wie die einzelnen Mechanismen unter der Haube heißen? (Optionales Technik-Glossar)</b></summary>
<br/>

| Verständliches Konzept | Name in der Codebasis | Speicherort |
| :--- | :--- | :--- |
| **Ihr Kontrollregler (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Bleistift-Entwurfsblatt (`/vfs`, `/diff`)** | `SessionVfs` (RAM-Overlay mit Basis-Hash-Prüfung vor `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Zeitmaschinen-Undo (`/undo`, `/restore`)** | `REWIND` (`WorkspaceSnapshotCas` SHA-256-Tresor + 16-MiB `ArenaAllocator`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Struktursicht vor dem Bearbeiten** | `SPIDER` (Code-ASTs, Import-Regeln, UI-Layout & Pop-up-Erkennung) | [`src/plumbing/`](../../src/plumbing/) |
| **Langzeit-Muskelgedächtnis & schnelle Warteschlange** | `BROCCOLI` (kalibriertes Workflow-Gedächtnis + dauerhafte 4-Heap `BroccoliJobQueue`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Zweimal hinsehen vor & nach dem Klick** | `Wrapper A` (Trefferfläche/Verdeckung/Desktop-Lease) + `Wrapper B` (Zustandsdelta-Nachweis) | [`src/core/`](../../src/core/) |
| **Schutz vor Produktions- & Löschbefehlen** | `TITAN-FIREWALL` + macOS `sandbox-exec` Seatbelt + `Policy::none()` HTTP | [`src/plumbing/`](../../src/plumbing/) |
| **Lesezeichen-Kontext & `$0`-Reserve-Umschalter** | 4-Breakpoint Rolling KV Cache + Hysterese-Faltung + Auth-Plan-Failover | [`src/infrastructure/`](../../src/infrastructure/) |
| **Saubere 5-Schichten-Ordnerregeln** | 5-Zonen-Joyzoning (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Heutige Industriestandards im Vergleich zu unserer Strategie

Warum einen neuen Motor von Grund auf in Rust und Swift bauen, statt noch eine Browser-Erweiterung oder einen Cloud-Wrapper auszuliefern? Weil **die zugrunde liegende Strategie alles verändert, was Sie im Alltag erleben — Geschwindigkeit, Preis, Privatsphäre und Zuverlässigkeit.**

![Cloud-Wrapper vs. Ihre eigene Hardware — Vergleich aufgeblähter Cloud-Browser-Stacks mit einem nativen Rust- und Apple-Silicon-Cockpit](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Unsere Produkt- und Engineering-Strategie im Vergleich

| Alltagsfrage | Typischer Industriestandard *(Pro-Sitz Electron-IDEs & Cloud-Agenten-VMs)* | Unsere Strategie in `HEAV3NS-MICRO` | Was sich für Sie ändert |
| :--- | :--- | :--- | :--- |
| **Wo läuft es?** | Schwerer Electron/Chromium-Editor oder gemietete entfernte Cloud-VMs | **Reiner Rust-Motor + natives macOS Swift/AppKit-Cockpit** auf Ihrem eigenen Rechner | Sofortiger Start, null Browser-RAM-Ballast, funktioniert mit lokalen Modellen offline |
| **Wie zahlen Sie?** | `$20–$49/Platz/Monat` plus undurchsichtige Credit-Limits oder Token-Aufschläge | **`$0` Classic für immer** (VS Code + CLI), **`$8/mo` Native Mac**, **`$39/mo` pauschal für 15 Plätze**, **0% Token-Aufschlag** | Behalten Sie Ihre bestehenden KI-Abos; Studios sparen bis zu **`$6,552/Jahr`** |
| **Was passiert, wenn die KI eine Datei kaputtmacht?** | Direkte Schreibvorgänge auf die Festplatte; verlässt sich auf `git checkout` (unordentlich bei schmutzigen oder Nicht-Git-Ordnern) | **Bleistift-Vorschau (`SessionVfs`) + `O(1)` SHA-256-Zeitmaschinen-Snapshots (`REWIND`)** | Diffs vor dem Schreiben prüfen und überall sauber zurückrollen |
| **Was passiert bei langen Aufgaben?** | Sendet aufgeblähten Verlauf bei jedem Zug neu (`$47`-Klippe); stürzt bei `402`/`429`-Limits ab | **4-Breakpoint-Speicherlesezeichen + Hysterese-Faltung + `$0`-Reserveumschaltung mitten im Zug** | Modelliert **`-94%`** CUA-Token-Ausgaben bei mehreren Schritten und null Abstürze mitten in der Aufgabe |
| **Wie klickt es auf Buttons?** | Langsame `~8.5 s`-Skripte feuern blinde Koordinaten ab und kämpfen gegen Ihre Maus | **`13.45 ms` native macOS-Bildschirmsicht + Doppelprüfung + sofortiges Zurücktreten für den Menschen** | **`~600×` schnellere** Bildschirmerkennung und null blinde Klickschleifen |
| **Wie ist Ihr Rechner geschützt?** | System-Prompt-Warnungen („bitte kein `rm -rf` ausführen“) bei offenem Shell-Zugriff | **5 physische Riegel in Rust & macOS**: Seatbelt-Sandbox, `TITAN`, HTTP ohne Redirects, Secret-Scrubbing, `--local-only`-Air-Gap | Sicherheit hängt nie davon ab zu hoffen, dass sich ein KI-Modell höflich benimmt |

---

## 💼 Zwei Türen, ein Motor: Gebaut für Entwickler, Teams und Stakeholder

Wir glauben, dass großartige Entwickler-Tools Ihr Vertrauen verdienen sollten, **bevor** sie einen Dollar verlangen — und Ihre Arbeit niemals als Geisel halten dürfen. Sowohl unsere kostenlose Classic-Oberfläche als auch unser handwerksfinanziertes Native-Mac-Cockpit nutzen **exakt denselben `HEAV3NS-MICRO` Rust-Motor** und teilen 100 % Ihrer Historie, Undo-Snapshots und Schlüssel.

| Tarif | Oberfläche | Preis | Was Sie erhalten |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | VS Code-Erweiterung + offene CLI | **`$0` für immer** | Vollständiger `HEAV3NS-MICRO` Rust-Motor, Bleistift-Entwurf `/diff`, sofortiges `REWIND`-Undo, strukturelle Sicherheitsprüfungen, integrierte kostenlose Modelle, **0% Aufschlag** über 65+ Anbieter. |
| **`Native` (`MEOWACC` Mac)** | Signiertes Swift/AppKit macOS-Cockpit | **`$8/mo` jährlich** (`$10/mo` monatlich) | Alles aus Classic + native macOS-Geschwindigkeit (null Electron), 4 gleichzeitige Workspace-Pods, parallele **Agenten-Schwärme**, **Auto-Review**, **Computer Use**, Sparkle-Updates. |
| **`Small Studio`** | Pauschal-Org-Lizenz (bis zu 15 Plätze) | **`$39/mo` jährlich** (`$49/mo` monatlich) | Natives Mac-Cockpit für Ihr ganzes Team (**`$2.60/Platz`** bei Vollauslastung), gemeinsames Schwarm-Radar, Spezialisten-Teams, Ausgaben-Observability & Audit-Pakete. |
| **`Enterprise`** | Organisationsweit Native (bis zu 250 Plätze) | **`$249/mo` jährlich** (`$299/mo` monatlich) | Alles aus Small Studio (**`$1.00/Platz`** bei Vollauslastung), Air-Gap-Governance mit `--local-only`, Nur-Lese-Plätze für Finanz-Auditoren & Prioritäts-SLA. |

### Warum der Preis so niedrig ist (Transparente Handwerks-Ökonomie)

Die meisten KI-IDEs verlangen `$20–$49/Platz/Monat`, weil sie Cloud-VMs mieten oder VC-Verluste querfinanzieren. Da **`HEAV3NS-MICRO` auf Ihrer eigenen Hardware läuft** und Ihre Token niemals weiterverkauft (`$0` Cloud-VM-Kosten, `$0` Token-Weiterverkauf), finanziert **`$8/mo` jährlich (`$10/mo` monatlich)** direkt die Apple-Developer-Notarisierung, die Pflege von 65 Anbietern und unabhängige Entwicklung ohne Ballast.

| Wer Sie sind | Monatlicher Stack mit `HEAV3NS` | Typischer Pro-Platz KI-IDE-Stack | Ihre jährliche Ersparnis |
| :--- | :--- | :--- | :---: |
| **Solo-Entwickler in VS Code / CLI** | **`$20/mo`** *(Ihr KI-Abo `$20` + Classic **`$0`**)* | `$40/mo` *(KI-Abo `$20` + IDE `$20`)* | **`$240 / Jahr`** |
| **Solo-Pilot auf Native Mac** | **`$28/mo`** *(Ihr KI-Abo `$20` + Native **`$8/mo`**)* | `$40/mo` *(KI-Abo `$20` + IDE/Cloud-VM `$20`)* | **`$144 / Jahr`** |
| **5-köpfiges Startup-Team** | **`$39/mo`** *(Small Studio pauschal · `$7.80/Platz`)* | `$195/mo` *(`5 × $39/Platz/Monat`)* | **`$1,872 / Jahr`** |
| **15-köpfiges Produkt-Studio** | **`$39/mo`** *(Small Studio pauschal · `$2.60/Platz`)* | `$585/mo` *(`15 × $39/Platz/Monat`)* | **`$6,552 / Jahr`** |

---

## 🗺️ Erreichte Meilensteine und die vier Horizonte vor uns

Wir liefern zuerst überprüfbare technische Fundamente — und teilen unsere langfristige Vision offen, damit Entwickler, Maintainer und Stakeholder genau wissen, was **heute** funktioniert und wohin sich diese Plattform **als Nächstes bewegt** (ausführliche Checkliste in [`ROADMAP.md`](../../ROADMAP.md)).

![Heute ausgeliefert bis zu den vier Horizonten vor uns — Fünf verifizierte Fundament-Meilensteine steigen durch vier zukünftige Horizont-Portale auf](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Bereits ausgeliefert und heute verifiziert (`v0.1.0` → `v1.1.26`)

| Meilenstein | Status | Was er für Nutzer geliefert hat |
| :--- | :---: | :--- |
| **1. Sicheres Undo & umkehrbarer Kern** | ✅ Live | Reiner Rust-Runtime-Kern, 5-stufiger `Shift+Tab`-Autonomie-Regler, Bleistift-Vorschauen via `/vfs`, `O(1)` SHA-256 `REWIND`-Undo und Offline-Verifizierung ohne Schlüssel (`--flight`). |
| **2. 65+ KI-Modelle mit 0% Aufschlag** | ✅ Live | Direkte Unterstützung für OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, lokales Ollama/vLLM und reines Rust ChatGPT OAuth PKCE — null Zwischenhändler-Steuer. |
| **3. Schnelle Schwärme & belastbare Warteschlangen** | ✅ Live | Paralleles Lesen / verriegeltes Schreiben (`3.65×` schnellere DAGs), dauerhafte 4-Heap-Prioritätswarteschlange (`66,805` Jobs/s), absturzsichere CRC32-Protokolle und 5-Ring-Sicherheitsabschirmung. |
| **4. Natives Mac-Cockpit & schnelle Sicht** | ✅ Live | Signierte Swift/AppKit-Desktop-App (`172` native Swift-Dateien), Multi-Bot-Studio, `13.45 ms` native macOS-Bildschirmsicht, prozessübergreifende Desktop-Leases und sofortiges menschliches Eingreifen. |
| **5. Intelligenter Kostenschutz & MCP (`v1.1.26`)** | ✅ Live | 4-Breakpoint-KV-Speicherlesezeichen, Hysterese-Faltung (`-94%` modellierte CUA-Kosten), `$0`-Backup-Failover mitten im Zug, Notfall-Selbstheilung bei Überlauf und **29 native MCP-Tools**. |

### Die vier Horizonte vor uns (Unsere langfristige Roadmap)

| Horizont | Ziel | Was wir als Nächstes bauen und warum es zählt |
| :--- | :---: | :--- |
| **Horizont I — Echtzeit-Bildschirmsicht mit 60 Hz** | `v0.2.0` | Direkte Anbindung an Zero-Copy macOS `ScreenCaptureKit`-Framebuffer und hardwaregestützte optische Glyphen-Verankerung (`< 16.6 ms` Vollbild-Wahrnehmung-bis-Aktion) plus vollständige bidirektionale MCP-Föderation, damit sich jedes Werkzeug und jeder Editor direkt einklinken kann. |
| **Horizont II — Zeitreise-Forks & Code-zu-Pixel-Verfolgung** | `v0.3.0` | Jeden anklickbaren Button auf Ihrem Bildschirm direkt bis zur exakten Quellcode-Zeile zurückverfolgen, die ihn gezeichnet hat — und parallele Agenten **3 isolierte Zeitreise-Universen forken** lassen, konkurrierende Fixes gleichzeitig testen und nur den verifizierten Gewinner zusammenführen. |
| **Horizont III — Selbstlernende Skills & Red-Blue-Verifizierung** | `v0.4.0` | Jedes knifflige Hindernis, das ein Agent löst, in einen automatisch getesteten, sicherheitsgeprüften, wiederverwendbaren Skill verwandeln, der projektübergreifend geteilt wird — und jedem Code-schreibenden Agenten vor jedem Commit einen unabhängigen gegnerischen Tester zur Seite stellen. |
| **Horizont IV — Hybride lokale + Frontier-Intelligenz** | `v1.0.0` | Sofortige Wahrnehmung, Sicherheitsverankerung und schnelle Prüfungen zum Preis von `$0` auf der eigenen Apple Silicon Neural Engine Ihres Macs ausführen, während Frontier-Modelle für tiefe architektonische Durchbrüche reserviert bleiben — damit jede Codebasis dauerhaft gesund und souverän bleibt. |

---

## 📊 Was Sie tatsächlich spüren: Verifizierte Geschwindigkeit und Sicherheit

Statt Sie um Vertrauen in Marketingversprechen zu bitten, wird jede einzelne Zahl unten **direkt auf einem Standard-Laptop** mit eingebauten Befehlen und **null API-Schlüsseln** gemessen:

![Was Sie tatsächlich spüren — Auf Ihrem Laptop verifiziert: 3.65x schnellere parallele Arbeit, 13.45 ms native Bildschirmsicht, 0% Aufschlag über 65+ Anbieter und 576/576 verifizierte Tests](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Was Sie im Alltag spüren | Verifizierter Messwert (`v1.1.26`) | So prüfen Sie es selbst |
| :--- | :--- | :--- |
| **Flüssige Mehr-Schritt-Workflows** | **`52 ms` vs. `190 ms` (`3.65×` schneller)** mit 100 % gültiger Audit-Kette | `heav3ns-micro work-bench --items 6` |
| **Nahezu verzögerungsfreie Bildschirmsicht** | **`13.45 ms` stabile AX-Beobachtung** (`0.06 ms` Frontmost-Prüfung vs. `~8.5 s`-Skripte) | In die native macOS-CUA-Brücke integriert |
| **Unsichtbarer Sicherheits-Overhead** | **`5.49M` Budget-Prüfungen/s** · **`66,805` Queue-Jobs/s** · **`14,095` dauerhafte Log-Frames/s** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Felsenfeste Zuverlässigkeit** | **`576` bestandene Rust-Tests (`0` fehlgeschlagen)** · **`5/5` Offline-Flugchecks** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Null Architektur-Verfall** | **`97.01%` Souveräne Stabilität · `100.0%` Makellos** über `797` Dateien (`0` Zyklen) | Kontinuierlich durch unseren Architektur-Linter verifiziert |

---

## 🚀 In 30 Sekunden ausprobieren (ohne API-Schlüssel)

### 1. In 10 Sekunden installieren

| Wie Sie installieren möchten | Befehl | Am besten geeignet für |
| :--- | :--- | :--- |
| **Einzeiler-Installer** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Schnellstes Setup (`--app` installiert auch die Mac-App) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Verwaltete macOS-Updates & saubere Deinstallation |
| **Mac-App bauen (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Signierter nativer Swift/AppKit-Desktop-Build |
| **Cargo (aus dem Quellcode)** | `cargo install --path .` | Rust-Entwickler, Linux & Mitwirkende |

### 2. Ihre ersten 3 Befehle

| Schritt | Ziel | Befehl | Was passiert |
| :---: | :--- | :--- | :--- |
| **1** | **Eine schlüsselfreie Testfahrt machen** | `heav3ns-micro demo` | Führt Sie durch sichere Bleistift-Entwürfe, `/diff` und sofortiges `/undo` — kein Konto und kein API-Schlüssel erforderlich |
| **2** | **Beliebige KI verbinden** | `heav3ns-micro init` | Wählen Sie aus **65+ Anbietern**, lokalem Ollama (`$0`) oder melden Sie sich mit Ihrem ChatGPT-Abo an |
| **3** | **Ihr Cockpit öffnen** | `heav3ns-micro` *(oder `cd native && swift run`)* | Startet das interaktive Terminal-Cockpit oder die native macOS-AppKit-App |

### 3. Im eigenen Tempo wachsen (4-stufige Einstiegsleiter)

```mermaid
flowchart LR
  S1["1. Offline testen (demo · --flight)"] --> S2["2. Nur ansehen (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Vorschau & Undo (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Schwärme & Bildschirmsteuerung (/legion · /spatial · mcp)"]
```

| Wenn Sie Folgendes möchten… | Drücken oder eingeben | Stellen Sie es sich vor wie… |
| :--- | :--- | :--- |
| **Einstellen, wie viel Freiheit die KI hat** | `Shift+Tab` oder `/mode` | Drehen an einem 5-stufigen Sicherheits-Dimmschalter |
| **Genauen Token-Verbrauch vor dem Senden sehen** | `/context` oder `heav3ns-micro preview-request` | Blick auf die Tankanzeige vor dem Abflug |
| **Entworfene Änderungen vor dem Speichern prüfen** | `/vfs`, `/diff`, `/commit` | Prüfen Ihrer Bleistift-Skizze vor dem Nachziehen mit Tinte |
| **Einen Zug sofort rückgängig machen** | `/undo` oder `/restore` | Drücken der Rückspultaste an der Zeitmaschine |
| **KI-Modelle mitten im Gespräch wechseln** | `/models` oder `heav3ns-micro providers` | Triebwerkswechsel mitten im Flug bei 0% Aufschlag |
| **Parallele Helfer oder Desktop-Steuerung starten** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Aussenden einer Spezialisten-Crew oder behandschuhter Hände |
| **Systemgesundheit prüfen & Speicherplatz freigeben** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Ein 1-Sekunden-Vorflugcheck |

---

## 🧰 Für Maintainer: Saubere Architektur in 5 Minuten

Ob Sie prüfen möchten, wie der Motor arbeitet, oder Ihren ersten PR einreichen wollen — die Codebasis (`552` Rust-Module + `172` Swift-Module) ist aufgebaut wie eine **gut geführte Küche**, in der jede Station genau eine klare Aufgabe hat und niemals die Bahn einer anderen Station kreuzt:

```mermaid
flowchart TD
    UI["Gastraum · src/ui/ (50 Rust) & native/ (172 Swift) — CLI, Native Mac-App, Stdio & MCP"]
    CORE["Küchenchef · src/core/ (180 Rust) — Turn-Schleife, Wavefront-Scheduler, Failover, Schwärme & CUA"]
    DOMAIN["Rezeptbuch · src/domain/ (140 Rust) — Reine Regeln, Typen & Interface-Ports (0% Disk-/Netzwerk-I/O)"]
    INFRA["Herd & Vorratskammer · src/infrastructure/ (106 Rust) — HTTP, OAuth, Undo-Tresor, Queue-WAL & macOS IPC"]
    PLUMBING["Messer & Vorbereitung · src/plumbing/ (74 Rust) — Zustandslose Parser, Mathematik, Seatbelt & Sicherheitsregeln"]

    UI -->|"Befehle & Nutzerabsicht"| CORE
    CORE -->|"orchestriert reine Verträge"| DOMAIN
    INFRA -->|"implementiert Domain-Ports"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### 10-Sekunden-Karte: „Wohin gehört mein Code?“

```mermaid
flowchart LR
    New["Neuer Code oder Fix"] --> Q1{"Reine Mathematik, Parser<br/>oder Sicherheitsregel?"}
    Q1 -- "Ja" --> P["src/plumbing/<br/>(zustandslos, 0 Importe nach oben)"]
    Q1 -- "Nein" --> Q2{"Reiner Datentyp oder<br/>Interface-Vertrag (0% I/O)?"}
    Q2 -- "Ja" --> D["src/domain/<br/>(<= 3 Structs pro Datei)"]
    Q2 -- "Nein" --> Q3{"Festplatte, HTTP, OAuth,<br/>WAL oder macOS IPC?"}
    Q3 -- "Ja" --> I["src/infrastructure/<br/>(implementiert Domain-Port)"]
    Q3 -- "Nein" --> Q4{"Workflow, Cache,<br/>Failover oder Schwarm-Logik?"}
    Q4 -- "Ja" --> C["src/core/<br/>(spricht über Domain-Ports)"]
    Q4 -- "Nein" --> U["src/ui/ oder native/<br/>(CLI · MCP · Mac-App)"]
```

### 5 praktische Übungen ohne API-Schlüssel (Jede Garantie lokal prüfen)

| # | Was Sie beweisen | Auszuführender Befehl | Was Sie sehen werden |
| :---: | :--- | :--- | :--- |
| **1** | **Durchgängige Offline-Zuverlässigkeit** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: Mehr-Schritt-Bearbeitungen, Selbstheilung bei falschen Argumenten, Retry & Abbruch |
| **2** | **Sicherer Bleistift-Entwurf & sofortiges Undo** | `heav3ns-micro demo` | Geführter interaktiver Rundgang durch Werkzeuge, `/diff` und Rollback ganz ohne API-Schlüssel |
| **3** | **3.65× parallele Geschwindigkeit + Audit-Sicherheit** | `heav3ns-micro work-bench --items 6` | `52 ms` Wavefront vs. `190 ms` Warteschlange + Fehlerbehebung (`auditChainHealthy: true`) |
| **4** | **Sub-Mikrosekunden-Sicherheit & Queue-Tempo** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` Enqueue/s, `5.49M` Budget-Ops/s, `14,095` dauerhafte CRC32-WAL-Frames/s |
| **5** | **Vollständige Rust-Unit- & Adversarial-Suite** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** über jeden Sicherheitsring, jedes Failover und jede Absturzwiederherstellung |

### „Moment — warum hat es mich gestoppt?“ (Freundlicher Schutzplanken-Erklärer)

| Was passiert ist | Warum es gestoppt hat (zu Ihrem Schutz) | 1-Schritt-Lösung |
| :--- | :--- | :--- |
| **Bearbeitung im `Plan`-Modus blockiert** | `Plan` ist ein strikter „Nur ansehen, nicht anfassen“-Erkundungsmodus | `Shift+Tab` drücken, um zu `Accept Edits` oder `Auto-Review` zu wechseln |
| **`.env` / `~/.ssh` / `~/.aws` blockiert** | Der Geheimnis-Schutz verhindert, dass private Zugangsdaten Ihren Rechner verlassen | Geheime Dateien selbst lokal prüfen oder Mock-Fixtures übergeben |
| **Bearbeitung wegen „Stale read“ abgelehnt** | Die Datei wurde auf der Festplatte geändert, seit die KI sie zuletzt gelesen hat (kein Überschreiben!) | Die KI die aktuelle Datei neu lesen lassen oder bei Unerwartetem `/undo` ausführen |
| **Pfad außerhalb des Projekts verweigert** | Die Abschirmung verhindert `../`- oder Symlink-Ausbrüche aus Ihrem Workspace | Zieldateien innerhalb Ihres aktiven Workspace-Ordners belassen |
| **Bildschirmklick meldete keine Änderung** | Die Doppelprüfung hat bemerkt, dass die UI nicht reagiert hat (z. B. durch ein Pop-up) | Den blockierenden Dialog schließen oder den Agenten sauber wiederherstellen lassen |

---

## 🧩 Wie Menschen `HEAV3NS-MICRO` in der Praxis einsetzen

| Wer es einsetzt | Alltagsszenario | Beste Betriebsart |
| :--- | :--- | :--- |
| **Solo- & Indie-Entwickler** | Features bauen und schnell refaktorisieren, ohne `$20+/mo` für einen Electron-Wrapper zu zahlen | `MEOWACC-VS` Classic (`$0` in VS Code) oder `heav3ns-micro` CLI |
| **Startups & Produkt-Studios** | 5–15 Entwickler mit schnellen nativen Cockpits und parallelen Schwärmen auf einer Pauschalrechnung ausstatten | `MEOWACC` Native Mac (`$39/mo` Small Studio für 15 Plätze) |
| **QA & Desktop-Automatisierung** | Browser- und macOS-Workflows zuverlässig automatisieren statt wackeliger `8.5 s`-Skripte | Native Mac CUA (`13.45 ms` Sicht) oder `heav3ns-micro mcp` (`29` Tools) |
| **Security-First- & Air-Gap-Teams** | Lokale Modelle (Ollama/vLLM) auf sensiblem Code ausführen – ganz ohne externe Netzwerkaufrufe | `heav3ns-micro --local-only --provider ollama` |
| **Open-Source-Maintainer** | Große Repositories sauber, vorhersehbar und einladend für Erst-Mitwirkende halten | `cargo test --lib`, `heav3ns-micro --flight` & `heav3ns-micro doctor` |
| **Tool- & Editor-Integratoren** | Einen deterministischen, sandboxed Agenten-Motor in bestehende IDEs oder CI-Pipelines einbetten | `heav3ns-micro mcp` (JSON-RPC 2.0) oder `heav3ns-micro stdio` |

---

## Lizenz

Lizenziert unter der **Apache License, Version 2.0**. Vollständige Bedingungen finden Sie in [`LICENSE`](../../LICENSE).
