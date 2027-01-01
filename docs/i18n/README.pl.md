<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Steruj AI na własnym komputerze, bez chmurowego podatku

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Twój natywny, chirurgicznie precyzyjny kokpit do inżynierii oprogramowania z AI • `$0` na zawsze w VS Code i CLI • 0% marży na tokenach

[![Wydanie](https://img.shields.io/badge/Wydanie-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Zweryfikowane testy](https://img.shields.io/badge/Zweryfikowane_testy-576_zaliczonych-2ea44f.svg?style=flat-square)](#-co-czujesz-w-praktyce-zweryfikowana-szybkość-i-bezpieczeństwo)
[![Architektura](https://img.shields.io/badge/Architektura-97.01%25_Sovereign-22d3ee.svg?style=flat-square)](#-dla-opiekunów-projektu-czysta-architektura-w-5-minut)
[![Marża na tokenach](https://img.shields.io/badge/Mar%C5%BCa_na_tokenach-0%25_Na_zawsze-ec4899.svg?style=flat-square)](#-dwoje-drzwi-jeden-silnik-dla-programistów-zespołów-i-decydentów)
[![Licencja](https://img.shields.io/badge/Licencja-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Nigdy wcześniej nie korzystałeś z kokpitu AI do programowania? Zacznij właśnie tutaj.</b><br/>
  <b>HEAV3NS-MICRO</b> pozwala AI czytać Twój projekt, szkicować zmiany „ołówkiem” przed dotknięciem plików na dysku, cofać każdy błąd jednym kliknięciem, a nawet bezpiecznie obsługiwać aplikacje desktopowe — działając natywnie na <b>Twoim własnym komputerze</b> z ponad <b>65+ dostawcami AI</b>, darmowymi modelami lokalnymi oraz planem <b>ChatGPT, Claude lub Gemini, za który już płacisz</b>, z <b>0% marży na zawsze</b>.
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

## 🧭 Zacznij od tego, po co tu jesteś

Nie musisz czytać całej tej strony jak instrukcji obsługi. Przejdź od razu do tego, co jest dla Ciebie ważne w tej chwili:

| Kim jesteś / Czego szukasz | Przejdź od razu tutaj | Potrzebny czas |
| :--- | :--- | :---: |
| **Dopiero zaczynasz z agentami AI do kodu** — *„Wyjaśnijcie prostym językiem, co to robi.”* | [Dlaczego to stworzyliśmy (misja i cel)](#-nasza-misja-i-cel-dlaczego-powstał-ten-projekt) → [Zobacz 5 krótkich animacji](#-zobacz-jak-to-działa-w-60-sekund-bez-żargonu) | 2 min |
| **Programista** — *„Chcę wypróbować za darmo bez żadnych kluczy API i zobaczyć porównanie.”* | [Wypróbuj w 30 sekund](#-wypróbuj-w-30-sekund-bez-żadnych-kluczy-api) · [Standardy branżowe vs nasza strategia](#-standardy-branżowe-dziś-vs-nasza-strategia) | 1 min |
| **Założyciel, menedżer lub interesariusz** — *„Pokażcie kalkulację cen, bezpieczeństwo i mapę drogową.”* | [Dwoje drzwi, jeden silnik](#-dwoje-drzwi-jeden-silnik-dla-programistów-zespołów-i-decydentów) · [Kamienie milowe i 4 horyzonty](#-osiągnięte-kamienie-milowe-i-cztery-horyzonty-przed-nami) | 3 min |
| **Opiekun projektu lub współtwórca** — *„Pokażcie, jak kod pozostaje czysty i jak uruchomić testy.”* | [Laboratorium opiekuna w 5 minut](#-dla-opiekunów-projektu-czysta-architektura-w-5-minut) · [Zweryfikowana szybkość i bezpieczeństwo](#-co-czujesz-w-praktyce-zweryfikowana-szybkość-i-bezpieczeństwo) | 5 min |

---

## 🎯 Nasza misja i cel: dlaczego powstał ten projekt

> [!IMPORTANT]
> **Nasza misja:** Dać każdemu twórcy, zespołowi i opiekunowi open-source **szybki, spokojny, odwracalny i w pełni należący do użytkownika kokpit** do autonomicznej inżynierii oprogramowania — działający natywnie na własnym sprzęcie, bez **ociężałej przeglądarki**, bez **marży na tokenach** i z **ludzkim osądem zawsze za sterami**.

### Problem, który dziś odczuwa każdy

Modele AI przekroczyły historyczną granicę: potrafią w kilka sekund przeczytać całe repozytoria, pisać nowe funkcje, naprawiać błędy, uruchamiać testy i klikać po prawdziwych aplikacjach.

Mimo to większość narzędzi AI do kodowania wciąż zmusza Cię do niewygodnego kompromisu:
- **Ciężkie karty przeglądarki**, które pochłaniają gigabajty pamięci RAM, a i tak zmuszają Cię do pilnowania każdej linijki zmian.
- **Podwójne rachunki:** płacenie `$20–$49` za stanowisko miesięcznie za nakładkę na edytor *oprócz* planu ChatGPT, Claude czy API, za który już płacisz — często z ukrytą marżą na tokenach.
- **Cichy niepokój:** zastanawianie się, czy następne polecenie AI nie nadpisze niezapisanego pliku, nie spali `$40` w przypadkowej pętli, nie kliknie niewłaściwego przycisku na ekranie albo nie odczyta Twoich sekretów z `.env`.

### Czym mamy nadzieję, że stanie się ten projekt

**`HEAV3NS-MICRO`** powstał z prostego przekonania: **inteligencja programistyczna powinna należeć do ludzi tworzących oprogramowanie, a nie do wynajmowanego pośrednika w chmurze.**

Mamy nadzieję, że ta platforma pomoże zapoczątkować spokojniejszą, bardziej rzemieślniczą erę tworzenia oprogramowania, w której:
1. **Twój komputer jest bazą główną.** Skompilowany w czystym języku Rust i natywnym macOS Swift/AppKit, całość działa lokalnie na Twoim sprzęcie — szybko, cicho i jest w stanie pracować nawet **w 100% offline** z lokalnymi modelami AI.
2. **Odważne delegowanie zadań jest w pełni bezpieczne.** Każda edycja zaczyna się „ołówkiem” przed zapisem na dysk, każdy krok ma punkt przywracania dostępny jednym kliknięciem (nawet poza Gitem), a pięć fizycznych blokad bezpieczeństwa stoi między pomyłką AI a Twoimi prywatnymi danymi.
3. **Świetne narzędzia rozwijają Twój warsztat, zamiast Cię uzależniać.** Zacznij za darmo na zawsze w VS Code lub w terminalu (`MEOWACC-VS` Classic), podłącz dowolnego z **65+ dostawców** lub swoje obecne subskrypcje AI z **0% marży**, a na natywny kokpit dla Maca przejdź dopiero wtedy, gdy zapragniesz szybkości wielu okien i równoległych rojów agentów.

![Dwoje drzwi, jeden suwerenny silnik — Classic ($0 w VS Code) i Native Mac ($8/mo) łączące się w rdzeniu Rust HEAV3NS-MICRO dla ponad 65 dostawców z 0% marży](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Zobacz, jak to działa w 60 sekund (bez żargonu)

Jeśli nigdy wcześniej nie korzystałeś z autonomicznego agenta do kodu, zapomnij o technicznych hasłach. Wszystko, co robi `HEAV3NS-MICRO`, sprowadza się do **pięciu prostych pomysłów na bezpieczeństwo i szybkość**, które możesz zobaczyć w ruchu poniżej.

![Pętla działania chirurgicznego kokpitu — 5-stopniowe pokrętło trybu pracy, kaseta cofania SHA-256 Rewind i 4-podowy rój w izolacji Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Najpierw szkicuj ołówkiem. Cofnij wszystko jednym kliknięciem.
**Jak jest dziś:** Większość narzędzi AI zapisuje zmiany bezpośrednio w prawdziwych plikach. Jeśli coś pójdzie nie tak w zaśmieconym folderze (albo takim bez Gita), sprzątanie szkód spada na Ciebie.
**Jak działa to tutaj:** Wybierasz, ile swobody dostaje AI (`Tylko podgląd`, `Najpierw zapytaj`, `Podgląd edycji` lub `Autopilot`). Zmiany powstają najpierw na **roboczej kartce ołówkiem**, dzięki czemu sprawdzisz diff przed zapisem — a automatyczny **zrzut Wehikułu Czasu** pozwala cofnąć jednocześnie pliki i stan rozmowy jednym kliknięciem.

![Animacja: najpierw szkicuj ołówkiem i cofaj wszystko jednym kliknięciem](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Szybkie zadania nigdy nie czekają za wolnymi (`3.65×` szybciej)
**Jak jest dziś:** Proste agenty wykonują kroki po kolei jak w jednopasmowym korku — trzy szybkie odczyty plików stoją bezczynnie za jedną powolną edycją. A co gorsza, równoległe boty potrafią edytować ten sam plik naraz i go uszkodzić.
**Jak działa to tutaj:** Zadania tylko do odczytu mkną **równoległymi pasami szybkiego ruchu**, podczas gdy zapisy do plików ustawiają się czysto w **jednym zablokowanym pasie zapisu** — skracając nasz wielokrokowy test porównawczy ze `190 ms` do `52 ms` (**`3.65×` szybciej**) bez żadnych kolizji plików.

![Animacja: szybkie zadania nigdy nie czekają za wolnymi](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Spójrz dwa razy przed kliknięciem — i zawsze trzymaj kierownicę
**Jak jest dziś:** Typowe skrypty do automatyzacji ekranu robią ospałe zrzuty ekranu trwające `~8.5 s`, klikają na ślepo w stare współrzędne (przypadkiem trafiając w wyskakujące okna) albo wyrywają Ci kontrolę nad własną myszą.
**Jak działa to tutaj:** Natywny podgląd ekranu macOS odczytuje strukturę interfejsu na żywo w **`13.45 ms`**, sprawdza *przed* kliknięciem, czy przycisku nie zasłania okno dialogowe, weryfikuje *po* kliknięciu, czy przycisk faktycznie zmienił stan, i **zatrzymuje się w ułamku sekundy, gdy tylko dotkniesz myszy lub klawiatury**.

![Animacja: spójrz dwa razy przed kliknięciem i zawsze trzymaj kierownicę](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Nigdy nie płać dwa razy za ten sam kontekst — i nigdy nie trać postępu w połowie zadania
**Jak jest dziś:** Przy długich zadaniach narzędzia AI wysyłają w kółko całe strony starej historii w każdej turze — windując rachunki za tokeny (`$47` przepalone w mgnieniu oka) — i przerywają pracę, gdy API osiągnie limit lub skończą się środki.
**Jak działa to tutaj:** Inteligentne **zakładki pamięci** utrzymują wcześniejszy kontekst w pamięci podręcznej (obniżając modelowany koszt wielokrokowego agenta ekranowego o **`~94%`**). Jeśli płatne API osiągnie limit w połowie pracy, automatyczny przełącznik płynnie przenosi zadanie na Twoją **istniejącą subskrypcję ChatGPT/Claude za `$0`** lub **lokalną Ollamę**, dzięki czemu praca kończy się bez utraty ani jednego zdania.

![Animacja: nigdy nie płać dwa razy za kontekst i nigdy nie przerywaj pracy w połowie zadania](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Pięć niezależnych blokad bezpieczeństwa chroni Twój komputer
**Jak jest dziś:** Wiele narzędzi agentowych po prostu *grzecznie prosi AI*, aby nie usuwało baz danych ani nie czytało haseł z `.env` — dając mu jednocześnie nieograniczony dostęp do terminala.
**Jak działa to tutaj:** Nawet jeśli AI źle zgadnie, **pięć niezależnych blokad egzekwowanych przez Rust i macOS** natychmiast je zatrzymuje (blokując ukryte przekierowania, kasowanie produkcji/baz danych, ucieczki z piaskownicy, wycieki sekretów i zapętlone wykonania), a Twoje przyciski **Pauza / Stop / Cofnij** działają natychmiastowo (`0 ms`).

![Animacja: pięć niezależnych blokad bezpieczeństwa chroni Twój komputer](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Pięć prostych obietnic, o których warto pamiętać

1. **Nic nie trafia na dysk bez Twojej zgody** — szkicuj ołówkiem, zatwierdzaj bezpiecznie, cofaj w dowolnej chwili.
2. **Szybkie odczyty, zablokowane zapisy** — równoległa prędkość bez wyścigów danych.
3. **Zero marży na tokenach, na zawsze** — korzystaj z dowolnego z **65+ dostawców AI**, darmowych modeli lokalnych lub swoich obecnych planów.
4. **Kursor zawsze należy do Ciebie** — automatyzacja ekranu sprawdza dwa razy i ustępuje natychmiast, gdy poruszysz myszą.
5. **Prawdziwe zabezpieczenia systemu operacyjnego, a nie grzeczne prośby** — bezpieczeństwo egzekwuje skompilowany kod Rust oraz macOS Seatbelt.

<details>
<summary>📖 <b>Ciekawi Cię, jak każdy mechanizm nazywa się pod maską? (Opcjonalny słowniczek techniczny)</b></summary>
<br/>

| Pojęcie prostym językiem | Nazwa w kodzie | Gdzie się znajduje |
| :--- | :--- | :--- |
| **Twoje pokrętło kontroli (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Robocza kartka ołówkiem (`/vfs`, `/diff`)** | `SessionVfs` (nakładka w RAM ze sprawdzeniem sumy bazowej przed `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Cofanie Wehikułem Czasu (`/undo`, `/restore`)** | `REWIND` (skarbiec SHA-256 `WorkspaceSnapshotCas` + 16-MiB `ArenaAllocator`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Strukturalne widzenie przed edycją** | `SPIDER` (drzewa AST kodu, reguły importów, układ UI i wykrywanie okienek popup) | [`src/plumbing/`](../../src/plumbing/) |
| **Pamięć mięśniowa i szybka kolejka** | `BROCCOLI` (kalibrowana pamięć przepływów pracy + trwała 4-kopcowa `BroccoliJobQueue`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Sprawdzenie dwa razy przed i po kliknięciu** | `Wrapper A` (hitbox/przesłonięcie/dzierżawa pulpitu) + `Wrapper B` (dowód zmiany stanu) | [`src/core/`](../../src/core/) |
| **Strażnik produkcji i destrukcyjnych poleceń** | `TITAN-FIREWALL` + macOS `sandbox-exec` Seatbelt + `Policy::none()` HTTP | [`src/plumbing/`](../../src/plumbing/) |
| **Kontekst z zakładkami i przełączanie na plan `$0`** | Krocząca pamięć podręczna KV z 4 punktami kontrolnymi + składanie z histerezą + failover planu | [`src/infrastructure/`](../../src/infrastructure/) |
| **Czyste 5-warstwowe reguły katalogów** | 5-strefowy Joyzoning (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Standardy branżowe dziś vs nasza strategia

Po co budować nowy silnik od zera w Rust i Swift zamiast wypuszczać kolejną wtyczkę przeglądarkową albo nakładkę w chmurze? Bo **strategia pod spodem zmienia wszystko, czego doświadczasz — szybkość, cenę, prywatność i niezawodność.**

![Nakładki chmurowe vs Twój własny sprzęt — porównanie ociężałych stosów przeglądarkowych z chmurowym podatkiem i natywnego kokpitu w Rust na Apple Silicon](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Jak wypada nasza strategia produktu i inżynierii

| Codzienne pytanie | Typowy standard branżowy *(IDE na Electronie za stanowisko i chmurowe VM-y)* | Nasza strategia w `HEAV3NS-MICRO` | Co zmienia się dla Ciebie |
| :--- | :--- | :--- | :--- |
| **Gdzie to działa?** | Ciężki edytor Electron/Chromium albo wynajmowane zdalne maszyny w chmurze | **Silnik w czystym Rust + natywny kokpit macOS Swift/AppKit** na Twoim komputerze | Natychmiastowy start, zero pożerania RAM-u przez przeglądarkę, praca offline na modelach lokalnych |
| **Jak płacisz?** | `$20–$49` za stanowisko/mies. plus niejasne limity kredytów lub marże na tokenach | **`$0` Classic na zawsze** (VS Code + CLI), **`$8/mo` Native Mac**, **`$39/mo` ryczałt na 15 stanowisk**, **0% marży na tokenach** | Zachowujesz obecne subskrypcje AI; studia oszczędzają do **`$6,552` rocznie** |
| **Co jeśli AI popsuje plik?** | Bezpośrednie zapisy na dysk; poleganie na `git checkout` (kłopotliwe bez Gita lub na brudnym drzewie) | **Szkic ołówkiem (`SessionVfs`) + migawki Wehikułu Czasu `O(1)` SHA-256 (`REWIND`)** | Oglądasz diffy przed zapisem na dysk i czysto cofasz zmiany w każdym folderze |
| **Co dzieje się przy długich zadaniach?** | Ponowne wysyłanie rozdętej historii co turę (klif `$47`); awarie przy limitach `402`/`429` | **4 punkty zakładek pamięci + składanie z histerezą + przełączenie awaryjne na `$0` w trakcie tury** | Modelowany spadek wydatków na tokeny wielokrokowego CUA o **`-94%`** i brak awarii w połowie pracy |
| **Jak klika w przyciski?** | Powolne skrypty `~8.5 s` strzelające w ciemno współrzędnymi i walczące z Twoją myszą | **Natywny podgląd ekranu macOS w `13.45 ms` + podwójna weryfikacja + natychmiastowe oddanie steru człowiekowi** | **`~600×` szybszy** odczyt ekranu i zero ślepych pętli klikania |
| **Jak chroniony jest komputer?** | Ostrzeżenia w prompcie systemowym („proszę nie uruchamiać `rm -rf`”) przy otwartej powłoce | **5 fizycznych blokad w Rust i macOS**: piaskownica Seatbelt, `TITAN`, HTTP bez przekierowań, czyszczenie sekretów, tryb `--local-only` | Bezpieczeństwo nigdy nie opiera się na nadziei, że model AI zachowa się grzecznie |

---

## 💼 Dwoje drzwi, jeden silnik: dla programistów, zespołów i decydentów

Wierzymy, że świetne narzędzia dla programistów powinny zapracować na Twoje zaufanie, **zanim** poproszą choćby o dolara — i nigdy nie więzić Twojej pracy. Zarówno nasza darmowa wersja Classic, jak i finansowany rzemieślniczo natywny kokpit dla Maca napędzane są przez **ten sam silnik Rust `HEAV3NS-MICRO`** i współdzielą 100% Twojej historii, migawek cofania oraz kluczy.

| Plan | Powierzchnia | Cena | Co otrzymujesz |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Rozszerzenie VS Code + otwarte CLI | **`$0` na zawsze** | Pełny silnik Rust `HEAV3NS-MICRO`, szkice ołówkiem `/diff`, natychmiastowe cofanie `REWIND`, kontrole bezpieczeństwa strukturalnego, wbudowane darmowe modele, **0% marży** u 65+ dostawców. |
| **`Native` (`MEOWACC` Mac)** | Podpisany kokpit macOS Swift/AppKit | **`$8/mo` rocznie** (`$10/mo` miesięcznie) | Wszystko z Classic + natywna szybkość macOS (zero Electrona), 4 równoczesne Pody robocze, równoległe **Roje Agentów**, **Auto-Review**, **Computer Use**, aktualizacje Sparkle. |
| **`Small Studio`** | Ryczałtowa licencja firmowa (do 15 stanowisk) | **`$39/mo` rocznie** (`$49/mo` miesięcznie) | Natywny kokpit Mac dla całego zespołu (**`$2.60` za stanowisko** przy limicie), współdzielony Radar Rojów, Zespoły Specjalistów, obserwowalność wydatków i pakiety audytowe. |
| **`Enterprise`** | Natywna licencja organizacyjna (do 250 stanowisk) | **`$249/mo` rocznie** (`$299/mo` miesięcznie) | Wszystko ze Small Studio (**`$1.00` za stanowisko** przy limicie), tryb izolacji sieciowej `--local-only`, stanowiska audytora finansowego tylko do odczytu i priorytetowe SLA. |

### Dlaczego cena jest tak niska (przejrzysta ekonomia rzemieślnicza)

Większość IDE AI żąda `$20–$49` za stanowisko miesięcznie, bo wynajmuje maszyny w chmurze albo spłaca straty funduszy VC. Ponieważ **`HEAV3NS-MICRO` działa na Twoim własnym sprzęcie** i nigdy nie odsprzedaje tokenów (`$0` kosztu chmurowych VM, `$0` marży na tokenach), opłata **`$8/mo` rocznie (`$10/mo` miesięcznie)** bezpośrednio finansuje notoryzację Apple Developer, utrzymanie 65 dostawców oraz niezależną inżynierię bez zbędnego balastu.

| Kim jesteś | Miesięczny koszt z `HEAV3NS` | Typowy koszt IDE AI za stanowisko | Tyle oszczędzasz rocznie |
| :--- | :--- | :--- | :---: |
| **Programista solo w VS Code / CLI** | **`$20/mo`** *(Twój plan AI `$20` + Classic **`$0`**)* | `$40/mo` *(plan AI `$20` + IDE `$20`)* | **`$240` / rok** |
| **Pilot solo na Native Mac** | **`$28/mo`** *(Twój plan AI `$20` + Native **`$8/mo`**)* | `$40/mo` *(plan AI `$20` + IDE/chmurowy VM `$20`)* | **`$144` / rok** |
| **5-osobowy zespół startupowy** | **`$39/mo`** *(Small Studio ryczałt · `$7.80` / os.)* | `$195/mo` *(`5 × $39` / os. / mies.)* | **`$1,872` / rok** |
| **15-osobowe studio produktowe** | **`$39/mo`** *(Small Studio ryczałt · `$2.60` / os.)* | `$585/mo` *(`15 × $39` / os. / mies.)* | **`$6,552` / rok** |

---

## 🗺️ Osiągnięte kamienie milowe i cztery horyzonty przed nami

Najpierw dostarczamy weryfikowalne fundamenty inżynieryjne — i otwarcie dzielimy się naszą długofalową wizją, aby programiści, opiekunowie oraz interesariusze wiedzieli dokładnie, co działa **już dziś** i dokąd ta platforma **zmierza dalej** (szczegółowa lista kontrolna w [`ROADMAP.md`](../../ROADMAP.md)).

![Od dostarczonych dziś do czterech horyzontów przed nami — pięć zweryfikowanych kamieni milowych fundamentu wznoszących się przez cztery przyszłe portale horyzontów](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Już dostarczone i zweryfikowane dziś (`v0.1.0` → `v1.1.26`)

| Kamień milowy | Status | Co dał użytkownikom |
| :--- | :---: | :--- |
| **1. Bezpieczne cofanie i odwracalny rdzeń** | ✅ Działa | Środowisko uruchomieniowe w czystym Rust, 5-stopniowe pokrętło autonomii `Shift+Tab`, szkice ołówkiem `/vfs`, cofanie `REWIND` `O(1)` SHA-256 i weryfikacja offline bez kluczy (`--flight`). |
| **2. 65+ modeli AI z 0% marży** | ✅ Działa | Bezpośrednie wsparcie dla OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, lokalnego Ollama/vLLM oraz czystego ChatGPT OAuth PKCE w Rust — zero podatku pośredników. |
| **3. Szybkie roje i odporne kolejki** | ✅ Działa | Równoległy odczyt / odgrodzony zapis (`3.65×` szybsze DAG-i), trwała 4-kopcowa kolejka priorytetowa (`66,805` zadań/s), odporne na awarie dzienniki CRC32 i 5-pierścieniowa izolacja bezpieczeństwa. |
| **4. Natywny kokpit Mac i szybki wzrok** | ✅ Działa | Podpisana aplikacja desktopowa Swift/AppKit (`172` natywne pliki Swift), Multi-Bot Studio, natywny podgląd ekranu macOS w `13.45 ms`, międzyprocesowe dzierżawy pulpitu i natychmiastowe przejęcie steru przez człowieka. |
| **5. Inteligentna ochrona kosztów i MCP (`v1.1.26`)** | ✅ Działa | 4-punktowe zakładki pamięci KV, składanie kontekstu z histerezą (`-94%` modelowanego kosztu CUA), przełączanie awaryjne na plan `$0` w połowie tury, samonaprawa przepełnień i **29 natywnych narzędzi MCP**. |

### Cztery horyzonty przed nami (nasza długofalowa mapa drogowa)

| Horyzont | Cel | Co budujemy dalej i dlaczego to ma znaczenie |
| :--- | :---: | :--- |
| **Horyzont I — Widzenie ekranu w czasie rzeczywistym 60 Hz** | `v0.2.0` | Bezpośrednie połączenie z bezkopiowymi buforami klatek macOS `ScreenCaptureKit` i sprzętowym rozpoznawaniem glifów optycznych (`< 16.6 ms` od percepcji całego ekranu do akcji) oraz pełna dwukierunkowa federacja MCP, by każde narzędzie lub edytor mogło się wpiąć od razu. |
| **Horyzont II — Rozwidlenia w czasie i śledzenie od kodu do piksela** | `v0.3.0` | Powiązanie każdego klikalnego przycisku na ekranie bezpośrednio z dokładną linią kodu źródłowego, która go narysowała — oraz umożliwienie równoległym agentom **rozgałęzienia 3 izolowanych wszechświatów podróży w czasie**, testowania konkurencyjnych poprawek jednocześnie i scalenia wyłącznie zweryfikowanego zwycięzcy. |
| **Horyzont III — Samouczące się umiejętności i weryfikacja Red-Blue** | `v0.4.0` | Zamiana każdej trudnej przeszkody pokonanej przez agenta w automatycznie przetestowaną, zweryfikowaną pod kątem bezpieczeństwa umiejętność wielokrotnego użytku dzieloną między projektami — oraz sparowanie każdego agenta piszącego kod z niezależnym testerem adwersarialnym przed każdym zatwierdzeniem. |
| **Horyzont IV — Hybrydowa inteligencja lokalno-graniczna** | `v1.0.0` | Wykonywanie błyskawicznej percepcji, kontroli bezpieczeństwa i szybkich sprawdzeń na Apple Silicon Neural Engine Twojego Maca za `$0`, przy jednoczesnym rezerwowaniu modeli granicznych do przełomowych decyzji architektonicznych — utrzymując każdą bazę kodu zdrową i suwerenną w trybie ciągłym. |

---

## 📊 Co czujesz w praktyce: zweryfikowana szybkość i bezpieczeństwo

Zamiast prosić Cię o zaufanie hasłom marketingowym, każdą poniższą liczbę **zmierzono bezpośrednio na zwykłym laptopie**, używając wbudowanych poleceń bez **żadnych kluczy API**:

![Co czujesz w praktyce — zweryfikowane na Twoim laptopie: 3.65x szybsza praca równoległa, 13.45 ms natywnego widzenia ekranu, 0% marży u 65+ dostawców i 576/576 zaliczonych testów](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Co odczuwasz na co dzień | Zweryfikowany pomiar (`v1.1.26`) | Jak zweryfikować to samodzielnie |
| :--- | :--- | :--- |
| **Błyskawiczne wielokrokowe przepływy** | **`52 ms` vs `190 ms` (`3.65×` szybciej)** przy w 100% poprawnym łańcuchu audytu | `heav3ns-micro work-bench --items 6` |
| **Niemal natychmiastowy wzrok ekranowy** | **`13.45 ms` stabilnej obserwacji AX** (`0.06 ms` sprawdzenie okna na wierzchu vs `~8.5 s` w skryptach) | Wbudowane w natywny mostek CUA dla macOS |
| **Niewidoczny narzut bezpieczeństwa** | **`5.49M` kontroli budżetu/s** · **`66,805` zadań kolejki/s** · **`14,095` trwałych ramek dziennika/s** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Niezawodność jak skała** | **`576` zaliczonych testów Rust (`0` błędów)** · **`5/5` testów lotnych offline** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Zero gnicia architektury** | **`97.01%` Sovereign Stability · `100.0%` bez skazy** w `797` plikach (`0` cykli) | Weryfikowane na bieżąco przez nasz linter architektoniczny |

---

## 🚀 Wypróbuj w 30 sekund (bez żadnych kluczy API)

### 1. Instalacja w 10 sekund

| Jak chcesz zainstalować | Polecenie | Najlepsze do |
| :--- | :--- | :--- |
| **Instalator jednowierszowy** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Najszybsza konfiguracja (`--app` instaluje także aplikację Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Zarządzane aktualizacje macOS i czyste odinstalowanie |
| **Zbuduj aplikację Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Podpisana natywna kompilacja desktopowa Swift/AppKit |
| **Cargo (ze źródeł)** | `cargo install --path .` | Programiści Rust, Linux i współtwórcy projektu |

### 2. Twoje pierwsze 3 polecenia

| Krok | Cel | Polecenie | Co się wydarzy |
| :---: | :--- | :--- | :--- |
| **1** | **Jazda próbna bez kluczy** | `heav3ns-micro demo` | Prowadzi Cię przez bezpieczne szkice ołówkiem, `/diff` i natychmiastowe `/undo` — bez konta i klucza API |
| **2** | **Podłącz dowolne AI** | `heav3ns-micro init` | Wybierz spośród **65+ dostawców**, lokalnej Ollamy (`$0`) lub zaloguj się planem ChatGPT |
| **3** | **Otwórz swój kokpit** | `heav3ns-micro` *(lub `cd native && swift run`)* | Uruchamia interaktywny kokpit w terminalu lub natywną aplikację macOS AppKit |

### 3. Rozwijaj się we własnym tempie (4-etapowa drabina wdrożenia)

```mermaid
flowchart LR
  S1["1. Wypróbuj offline (demo · --flight)"] --> S2["2. Tylko podgląd (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Podgląd i cofanie (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Roje agentów i sterowanie ekranem (/legion · /spatial · mcp)"]
```

| Gdy chcesz… | Naciśnij lub wpisz | Pomyśl o tym jak o… |
| :--- | :--- | :--- |
| **Zmienić poziom swobody AI** | `Shift+Tab` lub `/mode` | Przekręceniu 5-stopniowego pokrętła bezpieczeństwa |
| **Sprawdzić dokładne zużycie tokenów przed wysłaniem** | `/context` lub `heav3ns-micro preview-request` | Spojrzeniu na wskaźnik paliwa przed startem |
| **Przejrzeć szkice zmian przed zapisem** | `/vfs`, `/diff`, `/commit` | Sprawdzeniu szkicu ołówkiem przed pociągnięciem tuszem |
| **Natychmiast cofnąć turę** | `/undo` lub `/restore` | Naciśnięciu przycisku cofania w wehikule czasu |
| **Zmienić model AI w trakcie rozmowy** | `/models` lub `heav3ns-micro providers` | Wymianie silników w locie z 0% marży |
| **Uruchomić równoległych pomocników lub kontrolę pulpitu** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Wysłaniu zespołu specjalistów lub pracy w rękawiczkach |
| **Sprawdzić kondycję systemu i odzyskać miejsce** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Jednosekundowym przeglądzie przed startem |

---

## 🧰 Dla opiekunów projektu: czysta architektura w 5 minut

Niezależnie od tego, czy chcesz przeaudytować działanie silnika, czy wysłać swój pierwszy PR, baza kodu (`552` moduły Rust + `172` moduły Swift) jest zorganizowana jak **dobrze prowadzona kuchnia**, w której każde stanowisko ma jedno jasne zadanie i nigdy nie wchodzi w pas drugiego:

```mermaid
flowchart TD
    UI["Sala główna · src/ui/ (50 Rust) i native/ (172 Swift) — CLI, natywna aplikacja Mac, Stdio i MCP"]
    CORE["Szef kuchni · src/core/ (180 Rust) — pętla tury, harmonogram Wavefront, failover, roje i CUA"]
    DOMAIN["Księga przepisów · src/domain/ (140 Rust) — czyste reguły, typy i porty interfejsów (0% I/O dysku/sieci)"]
    INFRA["Kuchnia i spiżarnia · src/infrastructure/ (106 Rust) — HTTP, OAuth, skarbiec cofania, Queue WAL i IPC macOS"]
    PLUMBING["Noże i przygotowanie · src/plumbing/ (74 Rust) — bezstanowe parsery, matematyka, Seatbelt i reguły bezpieczeństwa"]

    UI -->|"polecenia i intencje użytkownika"| CORE
    CORE -->|"orkiestruje czyste kontrakty"| DOMAIN
    INFRA -->|"implementuje porty domeny"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Mapa w 10 sekund: „Gdzie powinien trafić mój kod?”

```mermaid
flowchart LR
    New["Nowy kod lub poprawka"] --> Q1{"Czysta matematyka, parser<br/>lub reguła bezpieczeństwa?"}
    Q1 -- "Tak" --> P["src/plumbing/<br/>(bezstanowe, 0 importów w górę)"]
    Q1 -- "Nie" --> Q2{"Czysty typ danych lub<br/>kontrakt interfejsu (0% I/O)?"}
    Q2 -- "Tak" --> D["src/domain/<br/>(<= 3 struktury na plik)"]
    Q2 -- "Nie" --> Q3{"Dysk, HTTP, OAuth,<br/>WAL lub IPC macOS?"}
    Q3 -- "Tak" --> I["src/infrastructure/<br/>(implementuje port domeny)"]
    Q3 -- "Nie" --> Q4{"Przepływ pracy, pamięć podręczna,<br/>failover lub logika roju?"}
    Q4 -- "Tak" --> C["src/core/<br/>(rozmawia przez porty domeny)"]
    Q4 -- "Nie" --> U["src/ui/ lub native/<br/>(CLI · MCP · aplikacja Mac)"]
```

### 5 praktycznych ćwiczeń bez kluczy (zweryfikuj każdą gwarancję lokalnie)

| # | Co udowodnisz | Polecenie do uruchomienia | Co zobaczysz |
| :---: | :--- | :--- | :--- |
| **1** | **Niezawodność end-to-end offline** | `heav3ns-micro --flight` | `5/5 PASS (100%)`: wielokrokowe edycje, samonaprawa błędnych argumentów, ponawianie i anulowanie |
| **2** | **Bezpieczny szkic ołówkiem i szybkie cofanie** | `heav3ns-micro demo` | Interaktywny spacer z przewodnikiem po narzędziach, `/diff` i cofaniu bez żadnych kluczy API |
| **3** | **3.65× szybkość równoległa + bezpieczeństwo audytu** | `heav3ns-micro work-bench --items 6` | `52 ms` wavefront vs `190 ms` kolejki czekania + odzyskiwanie po błędach (`auditChainHealthy: true`) |
| **4** | **Submikrosekundowe bezpieczeństwo i prędkość kolejki** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` zakolejkowań/s, `5.49M` operacji budżetowych/s, `14,095` trwałych ramek CRC32 WAL/s |
| **5** | **Pełny zestaw testów jednostkowych i adwersarialnych Rust** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** obejmujący każdy pierścień bezpieczeństwa, failover i odzyskiwanie po awarii |

### „Chwileczkę — dlaczego mnie zatrzymało?” (Przyjazny dekoder blokad)

| Co się stało | Dlaczego zatrzymało (chroniąc Cię) | Naprawa w 1 kroku |
| :--- | :--- | :--- |
| **Edycja zablokowana w trybie `Plan`** | `Plan` to ścisły tryb zwiedzania „patrz, nie dotykaj” | Naciśnij `Shift+Tab`, aby przełączyć na `Accept Edits` lub `Auto-Review` |
| **Zablokowano `.env` / `~/.ssh` / `~/.aws`** | Strażnik sekretów pilnuje, by prywatne dane uwierzytelniające nie opuściły komputera | Sprawdź pliki z sekretami lokalnie samodzielnie lub przekaż dane testowe |
| **Odrzucono edycję „nieświeżego odczytu”** | Plik zmienił się na dysku od ostatniego odczytu przez AI (brak nadpisywania zmian!) | Pozwól AI ponownie przeczytać najnowszą wersję pliku albo użyj `/undo`, jeśli zmiana była niespodziewana |
| **Odmowa ścieżki poza projektem** | Izolacja zapobiega ucieczkom przez `../` lub dowiązania symboliczne poza obszar roboczy | Trzymaj docelowe pliki wewnątrz aktywnego folderu roboczego |
| **Kliknięcie na ekranie nie wykazało zmiany** | Podwójna weryfikacja zauważyła, że interfejs nie zareagował (np. przez okienko popup) | Zamknij blokujące okno dialogowe albo pozwól agentowi czysto wyjść z sytuacji |

---

## 🧩 Realne scenariusze wdrożenia `HEAV3NS-MICRO`

| Kto wdraża | Codzienny scenariusz | Najlepszy sposób uruchomienia |
| :--- | :--- | :--- |
| **Twórcy solo i niezależni** | Szybkie budowanie funkcji i refaktoryzacja bez płacenia `$20+/mo` za nakładkę na Electronie | `MEOWACC-VS` Classic (`$0` w VS Code) lub CLI `heav3ns-micro` |
| **Startupy i studia produktowe** | Wyposażenie 5–15 inżynierów w szybkie natywne kokpity i równoległe roje na jednym ryczałcie | `MEOWACC` Native Mac (`$39/mo` Small Studio dla 15 stanowisk) |
| **QA i automatyzacja desktopowa** | Niezawodna automatyzacja przeglądarki i macOS bez kruchych skryptów `8.5 s` | Natywny Mac CUA (`13.45 ms` wzroku) lub `heav3ns-micro mcp` (`29` narzędzi) |
| **Zespoły Security-First i Air-Gapped** | Uruchamianie lokalnych modeli (Ollama/vLLM) na wrażliwym kodzie przy zerowych wywołaniach sieciowych na zewnątrz | `heav3ns-micro --local-only --provider ollama` |
| **Opiekunowie Open-Source** | Utrzymanie dużych repozytoriów w czystości, przewidywalności i przyjazności dla nowych kontrybutorów | `cargo test --lib`, `heav3ns-micro --flight` oraz `heav3ns-micro doctor` |
| **Integratorzy narzędzi i edytorów** | Osadzenie deterministycznego silnika agentowego w piaskownicy wewnątrz istniejących IDE lub potoków CI | `heav3ns-micro mcp` (JSON-RPC 2.0) lub `heav3ns-micro stdio` |

---

## Licencja

Objęto licencją **Apache License, Version 2.0**. Zobacz [`LICENSE`](../../LICENSE), aby zapoznać się z pełnymi warunkami.
