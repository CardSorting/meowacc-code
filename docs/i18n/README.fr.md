<!-- [LAYER: UI] -->
<!-- [DOC-VERSION: v2.1.0] -->
# HEAV3NS-MICRO — Pilotez l’IA sur votre propre ordinateur, sans taxe cloud

<div align="center">

```text
██╗  ██╗███████╗ █████╗ ██╗   ██╗██████╗ ███╗   ██╗███████╗      ███╗   ███╗██╗ ██████╗██████╗  ██████╗
██║  ██║██╔════╝██╔══██╗██║   ██║╚════██╗████╗  ██║██╔════╝      ████╗ ████║██║██╔════╝██╔══██╗██╔═══██╗
███████║█████╗  ███████║██║   ██║ █████╔╝██╔██╗ ██║███████╗█████╗██╔████╔██║██║██║     ██████╔╝██║   ██║
██╔══██║██╔══╝  ██╔══██║╚██╗ ██╔╝ ╚═══██╗██║╚██╗██║╚════██║╚════╝██║╚██╔╝██║██║██║     ██╔══██╗██║   ██║
██║  ██║███████╗██║  ██║ ╚████╔╝ ██████╔╝██║ ╚████║███████║      ██║ ╚═╝ ██║██║╚██████╗██║  ██║╚██████╔╝
╚═╝  ╚═╝╚══════╝╚═╝  ╚═╝  ╚═══╝  ╚═════╝ ╚═╝  ╚═══╝╚══════╝      ╚═╝     ╚═╝╚═╝ ╚═════╝╚═╝  ╚═╝ ╚═════╝
```

### Votre cockpit chirurgical natif pour l’ingénierie logicielle par IA • `$0` à vie dans VS Code et en CLI • 0% de marge sur les jetons

[![Version](https://img.shields.io/badge/Version-v1.1.26-0969da.svg?style=flat-square)](../../Cargo.toml)
[![Tests vérifiés](https://img.shields.io/badge/Tests_vérifiés-576_réussis-2ea44f.svg?style=flat-square)](#-ce-que-vous-ressentez-concrètement--vitesse-et-sécurité-vérifiées)
[![Architecture](https://img.shields.io/badge/Architecture-97.01%25_Souveraine-22d3ee.svg?style=flat-square)](#-pour-les-mainteneurs--une-architecture-propre-en-5-minutes)
[![Marge sur les jetons](https://img.shields.io/badge/Marge_jetons-0%25_à_vie-ec4899.svg?style=flat-square)](#-deux-portes-un-seul-moteur--conçu-pour-les-développeurs-les-équipes-et-les-décideurs)
[![Licence](https://img.shields.io/badge/Licence-Apache_2.0-blue.svg?style=flat-square)](../../LICENSE)

<p align="center">
  <b>Vous n’avez jamais utilisé de cockpit de code par IA ? Commencez ici.</b><br/>
  <b>HEAV3NS-MICRO</b> permet à l’IA de lire votre projet, de proposer des modifications au crayon avant de toucher à vos fichiers, d’annuler toute erreur en un clic et même de piloter des applications de bureau en toute sécurité — le tout en local sur <b>votre propre ordinateur</b> avec <b>65+ fournisseurs d’IA</b>, des modèles locaux gratuits et l’abonnement <b>ChatGPT, Claude ou Gemini que vous payez déjà</b>, avec <b>0% de marge à vie</b>.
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

## 🧭 Commencez par ce que vous êtes venu faire

Inutile de lire cette page comme un manuel. Allez droit à ce qui compte pour vous maintenant :

| Qui vous êtes / Ce que vous cherchez | Accès direct | Temps estimé |
| :--- | :--- | :---: |
| **Nouveau dans les agents de code IA** — *« Expliquez-moi ce que ça fait simplement. »* | [Pourquoi nous avons créé ce projet (Mission et espoir)](#-notre-mission-et-notre-espoir--pourquoi-ce-projet-existe) → [Voir 5 animations en direct](#-découvrez-comment-ça-fonctionne-en-60-secondes-sans-jargon) | 2 min |
| **Développeur** — *« Laissez-moi l’essayer gratuitement sans clé API et comparer. »* | [Essayez en 30 secondes](#-essayez-en-30-secondes-aucune-clé-api-requise) · [Standards de l’industrie vs notre stratégie](#-standards-de-lindustrie-aujourdhui-vs-notre-stratégie) | 1 min |
| **Fondateur, manager ou décideur** — *« Montrez-moi les tarifs, la sécurité et la feuille de route. »* | [Deux portes, un seul moteur](#-deux-portes-un-seul-moteur--conçu-pour-les-développeurs-les-équipes-et-les-décideurs) · [Jalons et feuille de route en 4 horizons](#-jalons-livrés-et-les-quatre-horizons-à-venir) | 3 min |
| **Mainteneur ou contributeur** — *« Montrez-moi comment le code reste propre et comment lancer les tests. »* | [Le labo mainteneur en 5 minutes](#-pour-les-mainteneurs--une-architecture-propre-en-5-minutes) · [Vitesse et sécurité vérifiées](#-ce-que-vous-ressentez-concrètement--vitesse-et-sécurité-vérifiées) | 5 min |

---

## 🎯 Notre mission et notre espoir : pourquoi ce projet existe

> [!IMPORTANT]
> **Notre mission :** Offrir à chaque développeur, chaque équipe et chaque mainteneur open source un **cockpit rapide, serein, réversible et maîtrisé par l’utilisateur** pour l’ingénierie logicielle autonome — exécuté nativement sur votre propre processeur, avec **zéro lourdeur de navigateur**, **zéro marge sur les jetons**, et **le jugement humain toujours aux commandes**.

### Le problème que tout le monde ressent aujourd’hui

Les modèles d’IA ont franchi un seuil historique : ils savent désormais lire des dépôts entiers, écrire des fonctionnalités, corriger des bugs, exécuter des tests et cliquer dans de vraies applications en quelques secondes.

Pourtant, la plupart des outils de code par IA vous imposent encore un compromis inconfortable :
- **Des onglets de navigateur lourds** qui consomment des gigaoctets de RAM tout en vous obligeant à surveiller les changements ligne par ligne.
- **Une double facturation :** payer `$20–$49/poste/mois` pour une surcouche d’éditeur *en plus* de l’abonnement ChatGPT, Claude ou API que vous payez déjà — souvent avec des marges cachées sur les jetons.
- **Une inquiétude permanente :** se demander si la prochaine commande de l’IA va écraser un fichier non enregistré, brûler `$40` dans une boucle accidentelle, cliquer sur le mauvais bouton à l’écran ou lire vos secrets `.env`.

### Ce que nous espérons que ce projet devienne

**`HEAV3NS-MICRO`** est né d’une conviction simple : **l’intelligence logicielle doit appartenir aux personnes qui construisent le logiciel, pas à un intermédiaire cloud en location.**

Nous espérons que cette plateforme contribuera à ouvrir une ère de développement plus sereine et plus exigeante où :
1. **Votre ordinateur est votre base.** Compilé en pur Rust et en Swift/AppKit natif macOS, tout tourne localement sur votre propre matériel — rapide, silencieux, et même capable de fonctionner **100 % hors ligne** avec des modèles d’IA locaux.
2. **Déléguer avec audace devient totalement sûr.** Chaque modification commence au crayon avant d’atteindre le disque, chaque étape dispose d’un point de restauration en un clic (même hors Git), et cinq verrous physiques se dressent entre une erreur de l’IA et vos données privées.
3. **Les bons outils démultiplient votre savoir-faire sans vous enfermer.** Commencez gratuitement à vie dans VS Code ou votre terminal (`MEOWACC-VS` Classic), branchez n’importe lequel des **65+ fournisseurs** ou vos abonnements IA existants à **0% de marge**, et passez au cockpit Mac natif uniquement quand vous souhaitez la vitesse multifenêtre et les essaims parallèles.

![Deux portes, un moteur souverain — Classic ($0 dans VS Code) et Native Mac ($8/mo) convergeant vers le cœur Rust HEAV3NS-MICRO sur 65+ fournisseurs à 0% de marge](../visuals/heav3ns_two_doors_cockpit_hero_v1.jpg)

---

## 🎬 Découvrez comment ça fonctionne en 60 secondes (sans jargon)

Si vous n’avez jamais utilisé d’agent de code autonome, oubliez le jargon technique. Tout ce que fait `HEAV3NS-MICRO` repose sur **cinq idées simples de sécurité et de vitesse** à voir en action ci-dessous.

![Boucle opératoire du cockpit chirurgical — Sélecteur de posture à 5 crans, cassette de retour arrière SHA-256 REWIND et essaim de 4 pods sous confinement Seatbelt](../visuals/heav3ns_surgical_cockpit_story_v1.jpg)

### 1. Esquissez d’abord au crayon. Annulez tout en un clic.
**Ce qui se passe aujourd’hui :** La plupart des outils d’IA écrivent directement sur vos vrais fichiers. En cas d’erreur dans un dossier encombré (ou sans Git), c’est à vous de réparer les dégâts.
**Ce qui se passe ici :** Vous choisissez le degré de liberté accordé à l’IA (`Lecture seule`, `Demander d’abord`, `Aperçu des modifications` ou `Pilote automatique`). Les changements sont d’abord rédigés sur une **feuille d’aperçu au crayon** afin que vous puissiez inspecter le diff avant d’enregistrer — et un **instantané Time-Machine automatique** vous permet de revenir en arrière sur les fichiers et la conversation en un clic.

![Animation Esquisser d’abord au crayon et tout annuler en un clic](../visuals/01_pencil_first_instant_undo_v2.0.0.gif)

### 2. Les tâches rapides n’attendent jamais derrière les lentes (`3.65×` plus rapide)
**Ce qui se passe aujourd’hui :** Les agents naïfs avancent étape par étape comme un embouteillage sur une seule voie : trois lectures rapides de fichiers restent bloquées derrière une écriture lente. Ou pire, des bots parallèles modifient le même fichier en même temps et le corrompent.
**Ce qui se passe ici :** Les tâches en lecture seule filent sur des **voies rapides parallèles**, tandis que les modifications de fichiers s’alignent proprement sur une **unique voie d’écriture verrouillée** — réduisant notre benchmark multi-étapes en direct de `190 ms` à `52 ms` (**`3.65×` plus rapide**) sans aucune collision de fichiers.

![Animation Les tâches rapides n’attendent jamais derrière les lentes](../visuals/02_fast_lanes_no_traffic_jam_v2.0.0.gif)

### 3. Regardez deux fois avant de cliquer — et gardez toujours le volant
**Ce qui se passe aujourd’hui :** Les scripts classiques d’automatisation d’écran prennent de lentes captures en `~8.5 s`, cliquent à l’aveugle sur d’anciennes coordonnées (en frappant des fenêtres surgissantes par erreur) ou vous disputent le contrôle de votre propre souris.
**Ce qui se passe ici :** La vision d’écran native macOS lit la structure réelle de l’interface en **`13.45 ms`**, vérifie qu’un bouton n’est pas masqué par une fenêtre *avant* de cliquer, confirme que l’état du bouton a réellement changé *après* le clic, et **se met en pause dès que vous touchez votre souris ou votre clavier**.

![Animation Regarder deux fois avant de cliquer et garder toujours le volant](../visuals/03_look_twice_keep_the_wheel_v2.0.0.gif)

### 4. Ne payez jamais deux fois pour le même contexte — ne plantez jamais en pleine tâche
**Ce qui se passe aujourd’hui :** Sur les tâches longues, les outils d’IA renvoient des pages d’historique complet à chaque tour — faisant exploser la facture de jetons (jusqu’à `$47` brûlés) — et plantent net si une API atteint une limite de débit ou manque de crédit.
**Ce qui se passe ici :** Des **signets mémoire intelligents** gardent le contexte précédent en cache (réduisant le coût modélisé d’un agent d’écran multi-étapes d’environ **`-94%`**). Si une API facturée à l’usage atteint une limite en cours de tâche, une bascule automatique redirige sans couture vers votre **abonnement ChatGPT/Claude existant à `$0`** ou vers **Ollama local** afin que votre tâche se termine sans perdre une seule phrase.

![Animation Ne jamais payer deux fois pour le contexte et ne jamais planter en pleine tâche](../visuals/04_bookmark_memory_zero_crash_switch_v2.0.0.gif)

### 5. Cinq verrous de sécurité indépendants protègent votre ordinateur
**Ce qui se passe aujourd’hui :** Beaucoup d’outils d’agent se contentent de *demander poliment à l’IA* de ne pas supprimer de bases de données ou de ne pas lire vos mots de passe `.env` — tout en lui laissant un terminal sans restriction.
**Ce qui se passe ici :** Même si une IA fait une mauvaise supposition, **cinq verrous indépendants appliqués par Rust et macOS** la bloquent net (empêchant les redirections secrètes, les effacements de production/BDD, les évasions de bac à sable, les fuites de secrets et les boucles incontrôlées) tandis que vos boutons **Pause / Stop / Annuler** restent instantanés en permanence (`0 ms`).

![Animation Cinq verrous de sécurité indépendants protègent votre ordinateur](../visuals/05_five_safety_locks_your_computer_v2.0.0.gif)

### 🧠 Cinq promesses simples à retenir

1. **Rien ne touche le disque sans votre accord** — prévisualisez au crayon, validez en sécurité, annulez à tout moment.
2. **Lectures rapides, écritures verrouillées** — la vitesse du parallèle sans conditions de course.
3. **Zéro marge sur les jetons, à vie** — utilisez n’importe lequel des **65+ fournisseurs d’IA**, des modèles locaux gratuits ou vos abonnements existants.
4. **Le curseur reste toujours le vôtre** — l’automatisation d’écran vérifie deux fois et cède la place dès que vous bougez.
5. **De vrais garde-fous OS, pas des consignes polies** — la sécurité est appliquée en Rust compilé et via Seatbelt macOS.

<details>
<summary>📖 <b>Curieux de savoir comment s’appelle chaque mécanisme sous le capot ? (Glossaire technique facultatif)</b></summary>
<br/>

| Concept en langage clair | Nom dans le code source | Emplacement |
| :--- | :--- | :--- |
| **Votre sélecteur de contrôle (`Shift+Tab`)** | `ExecutionPosture` (`Plan`, `Ask`, `AcceptEdits`, `AutoReview`, `FullAccess`) | [`src/domain/`](../../src/domain/) |
| **Feuille d’aperçu au crayon (`/vfs`, `/diff`)** | `SessionVfs` (surcouche RAM avec contrôle de hachage de référence avant `/commit`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Annulation Time-Machine (`/undo`, `/restore`)** | `REWIND` (coffre SHA-256 `WorkspaceSnapshotCas` + `ArenaAllocator` de 16 Mio) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Vision structurelle avant d’éditer** | `SPIDER` (AST de code, règles d’import, mise en page UI et détection de fenêtres surgissantes) | [`src/plumbing/`](../../src/plumbing/) |
| **Mémoire musculaire et file rapide** | `BROCCOLI` (mémoire de workflows calibrée + file durable 4-tas `BroccoliJobQueue`) | [`src/infrastructure/`](../../src/infrastructure/) |
| **Regarder deux fois avant et après le clic** | `Wrapper A` (zone de clic/occlusion/bail bureau) + `Wrapper B` (preuve de delta d’état) | [`src/core/`](../../src/core/) |
| **Garde de production et commandes destructrices** | `TITAN-FIREWALL` + Seatbelt `sandbox-exec` macOS + HTTP `Policy::none()` | [`src/plumbing/`](../../src/plumbing/) |
| **Contexte à signets et bascule de secours `$0`** | Cache KV glissant à 4 points d’arrêt + repli à hystérésis + bascule Auth-Plan | [`src/infrastructure/`](../../src/infrastructure/) |
| **Règles propres de dossiers en 5 couches** | Joyzoning en 5 zones (`PLUMBING → DOMAIN ← INFRASTRUCTURE ← CORE ← UI`) | [`src/`](../../src/) |

</details>

---

## 🌍 Standards de l’industrie aujourd’hui vs notre stratégie

Pourquoi bâtir un nouveau moteur de zéro en Rust et Swift au lieu de publier une énième extension navigateur ou surcouche cloud ? Parce que **la stratégie sous-jacente change tout ce que vous vivez au quotidien — vitesse, prix, confidentialité et fiabilité.**

![Surcouches cloud vs votre propre processeur — Comparaison entre des piles navigateur lourdes taxées par le cloud et un cockpit natif Rust et Apple Silicon](../visuals/heav3ns_industry_comparison_v2.0.0.jpg)

### Comparatif de notre stratégie produit et technique

| Question du quotidien | Standard habituel du marché *(IDE Electron par poste et VM d’agents cloud)* | Notre stratégie dans `HEAV3NS-MICRO` | Ce qui change pour vous |
| :--- | :--- | :--- | :--- |
| **Où cela s’exécute-t-il ?** | Éditeur Electron/Chromium lourd ou VM cloud distante louée | **Moteur pur Rust + cockpit natif macOS Swift/AppKit** sur votre machine | Démarrage instantané, zéro surcharge RAM navigateur, fonctionne hors ligne en local |
| **Comment payez-vous ?** | `$20–$49/poste/mois` plus des limites de crédit opaques ou marges sur les jetons | **`$0` Classic à vie** (VS Code + CLI), **`$8/mo` Mac natif**, **`$39/mo` forfait 15 postes**, **0% de marge** | Conservez vos abonnements IA ; les studios économisent jusqu’à **`$6,552/an`** |
| **Et si l’IA casse un fichier ?** | Écritures directes sur disque ; dépend de `git checkout` (chaotique sans Git ou sur arbre sale) | **Aperçu au crayon (`SessionVfs`) + instantanés SHA-256 Time-Machine `O(1)` (`REWIND`)** | Inspectez les diffs avant écriture disque et revenez en arrière proprement partout |
| **Que se passe-t-il sur les tâches longues ?** | Renvoie tout l’historique à chaque tour (falaise à `$47`) ; plante sur limites `402`/`429` | **Signets mémoire 4 points + repli à hystérésis + bascule de secours `$0` en plein tour** | Dépense CUA multi-étapes modélisée à **`-94%`** et zéro plantage en cours de tâche |
| **Comment clique-t-il les boutons ?** | Scripts lents en `~8.5 s` tirant des coordonnées aveugles qui luttent avec votre souris | **Vision d’écran macOS native en `13.45 ms` + double vérification + priorité humaine immédiate** | Lecture d’écran **`~600×` plus rapide** et zéro boucle de clics aveugles |
| **Comment votre machine est-elle protégée ?** | Avertissements dans le prompt système (« merci de ne pas lancer `rm -rf` ») avec shell ouvert | **5 verrous physiques en Rust & macOS** : bac à sable Seatbelt, `TITAN`, HTTP sans redirection, nettoyage des secrets, isolation `--local-only` | La sécurité ne dépend jamais de la bonne volonté d’un modèle d’IA |

---

## 💼 Deux portes, un seul moteur : conçu pour les développeurs, les équipes et les décideurs

Nous pensons que les grands outils de développement doivent mériter votre confiance **avant** de demander un dollar — et ne jamais prendre votre travail en otage. Notre interface Classic gratuite comme notre cockpit Mac natif financé par l’artisanat exécutent **exactement le même moteur Rust `HEAV3NS-MICRO`** et partagent 100 % de votre historique, de vos instantanés d’annulation et de vos clés.

| Offre | Interface | Tarif | Ce que vous obtenez |
| :--- | :--- | :---: | :--- |
| **`Classic` (`MEOWACC-VS`)** | Extension VS Code + CLI ouverte | **`$0` à vie** | Moteur Rust `HEAV3NS-MICRO` complet, brouillons crayon `/diff`, annulation instantanée `REWIND`, contrôles de sécurité structurels, modèles gratuits intégrés, **0% de marge** sur 65+ fournisseurs. |
| **`Native` (`MEOWACC` Mac)** | Cockpit macOS signé Swift/AppKit | **`$8/mo` annuel** (`$10/mo` mensuel) | Tout Classic + vitesse macOS native (zéro Electron), 4 Pods d’espace de travail simultanés, **Essaims d’agents** parallèles, **Auto-Review**, **Computer Use**, mises à jour Sparkle. |
| **`Small Studio`** | Licence forfaitaire d’organisation (jusqu’à 15 postes) | **`$39/mo` annuel** (`$49/mo` mensuel) | Cockpit Mac natif pour toute votre équipe (**`$2.60/poste`** au plafond), Radar d’essaim partagé, Équipes de spécialistes, observabilité des dépenses et paquets d’audit. |
| **`Enterprise`** | Natif à l’échelle de l’organisation (jusqu’à 250 postes) | **`$249/mo` annuel** (`$299/mo` mensuel) | Tout Small Studio (**`$1.00/poste`** au plafond), gouvernance hors réseau `--local-only`, sièges d’auditeur Finance en lecture seule et SLA prioritaire. |

### Pourquoi le prix est-il si bas ? (Économie artisanale transparente)

La plupart des IDE IA facturent `$20–$49/poste/mois` parce qu’ils louent des VM cloud ou financent la croissance à perte. Comme **`HEAV3NS-MICRO` tourne sur votre propre matériel** et ne revend jamais vos jetons (`$0` de coût VM cloud, `$0` de revente de jetons), **`$8/mo` en annuel (`$10/mo` en mensuel)** finance directement la notarisation Apple Developer, la maintenance des 65 fournisseurs et une ingénierie indépendante sans superflu.

| Votre profil | Pile mensuelle avec `HEAV3NS` | Pile IDE IA classique par poste | Vous économisez chaque année |
| :--- | :--- | :--- | :---: |
| **Développeur solo dans VS Code / CLI** | **`$20/mo`** *(Votre forfait IA `$20` + Classic **`$0`**)* | `$40/mo` *(Forfait IA `$20` + IDE `$20`)* | **`$240 / an`** |
| **Pilote solo sur Mac natif** | **`$28/mo`** *(Votre forfait IA `$20` + Native **`$8/mo`**)* | `$40/mo` *(Forfait IA `$20` + IDE/VM cloud `$20`)* | **`$144 / an`** |
| **Équipe startup de 5 personnes** | **`$39/mo`** *(Forfait Small Studio · `$7.80/poste`)* | `$195/mo` *(`5 × $39/poste/mo`)* | **`$1,872 / an`** |
| **Studio produit de 15 personnes** | **`$39/mo`** *(Forfait Small Studio · `$2.60/poste`)* | `$585/mo` *(`15 × $39/poste/mo`)* | **`$6,552 / an`** |

---

## 🗺️ Jalons livrés et les quatre horizons à venir

Nous livrons d’abord des fondations d’ingénierie vérifiables — et partageons ouvertement notre vision à long terme pour que développeurs, mainteneurs et décideurs sachent exactement ce qui fonctionne **aujourd’hui** et vers où va la plateforme **demain** (liste détaillée dans [`ROADMAP.md`](../../ROADMAP.md)).

![Livrés aujourd’hui vers les quatre horizons à venir — Cinq jalons fondateurs vérifiés s’élevant vers quatre portails d’horizons futurs](../visuals/heav3ns_mission_horizons_v2.0.0.jpg)

### Déjà livré et vérifié aujourd’hui (`v0.1.0` → `v1.1.26`)

| Jalon | Statut | Ce qu’il apporte aux utilisateurs |
| :--- | :---: | :--- |
| **1. Annulation sûre et cœur réversible** | ✅ En production | Runtime pur Rust, sélecteur d’autonomie `Shift+Tab` à 5 crans, aperçus au crayon `/vfs`, annulation `REWIND` SHA-256 `O(1)` et vérification hors ligne sans clé (`--flight`). |
| **2. 65+ modèles d’IA à 0% de marge** | ✅ En production | Prise en charge directe d’OpenAI, Anthropic, Google Gemini, DeepSeek, Groq, OpenRouter, Ollama/vLLM locaux et OAuth PKCE ChatGPT en pur Rust — zéro taxe d’intermédiaire. |
| **3. Essaims rapides et files résilientes** | ✅ En production | Ordonnancement lectures parallèles / écritures cloisonnées (`3.65×` plus rapide sur DAG), file prioritaire durable à 4 tas (`66,805` tâches/s), journaux CRC32 résistants aux pannes et confinement à 5 anneaux. |
| **4. Cockpit Mac natif et vision rapide** | ✅ En production | Application bureau Swift/AppKit signée (`172` fichiers Swift natifs), Studio Multi-Bots, vision d’écran macOS native en `13.45 ms`, baux bureau inter-processus et reprise humaine instantanée. |
| **5. Garde de coûts intelligent et MCP (`v1.1.26`)** | ✅ En production | Signets mémoire KV 4 points, repli à hystérésis (`-94%` de coût CUA modélisé), bascule de secours `$0` en plein tour, auto-guérison de dépassement d’urgence et **29 outils MCP natifs**. |

### Les quatre horizons à venir (notre feuille de route long terme)

| Horizon | Cible | Ce que nous construisons ensuite et pourquoi c’est important |
| :--- | :---: | :--- |
| **Horizon I — Vision d’écran 60 Hz en temps réel** | `v0.2.0` | Connexion directe aux tampons vidéo zéro-copie `ScreenCaptureKit` de macOS et ancrage optique matériel des glyphes (`< 16.6 ms` de la perception plein écran à l’action), plus fédération MCP bidirectionnelle complète pour brancher n’importe quel outil ou éditeur. |
| **Horizon II — Branches temporelles et traçage code-vers-pixel** | `v0.3.0` | Relier chaque bouton cliquable à l’écran directement à la ligne exacte de code source qui l’a dessiné — et laisser des agents parallèles **bifurquer 3 univers temporels isolés**, tester des correctifs concurrents simultanément et ne fusionner que le gagnant vérifié. |
| **Horizon III — Compétences auto-apprenantes et vérification Rouge-Bleu** | `v0.4.0` | Transformer chaque obstacle complexe résolu par un agent en une compétence réutilisable automatiquement testée et auditée en sécurité entre vos projets — et associer chaque agent d’écriture à un testeur antagoniste indépendant avant toute validation. |
| **Horizon IV — Intelligence hybride locale + frontière** | `v1.0.0` | Exécuter la perception instantanée, l’ancrage de sécurité et les vérifications rapides sur le Neural Engine Apple Silicon de votre Mac à `$0`, tout en réservant les modèles frontière aux percées architecturales — pour garder chaque base de code saine et souveraine en continu. |

---

## 📊 Ce que vous ressentez concrètement : vitesse et sécurité vérifiées

Au lieu de vous demander de croire des promesses marketing, chaque chiffre ci-dessous est **mesuré directement sur un ordinateur portable standard** à l’aide de commandes intégrées et avec **zéro clé API** :

![Ce que vous ressentez concrètement — Vérifié sur votre ordinateur portable : travail parallèle 3.65x plus rapide, vision d’écran native en 13.45 ms, 0% de marge sur 65+ fournisseurs et 576/576 tests réussis](../visuals/heav3ns_verified_speed_safety_v2.0.0.jpg)

| Ce que vous ressentez au quotidien | Mesure vérifiée (`v1.1.26`) | Comment le vérifier vous-même |
| :--- | :--- | :--- |
| **Workflows multi-étapes réactifs** | **`52 ms` contre `190 ms` (`3.65×` plus rapide)** avec chaîne d’audit 100 % valide | `heav3ns-micro work-bench --items 6` |
| **Vision d’écran quasi instantanée** | **`13.45 ms` en observation AX continue** (`0.06 ms` pour fenêtre active contre `~8.5 s` en scripts) | Intégré au pont CUA natif macOS |
| **Surcoût de sécurité invisible** | **`5.49M` contrôles budget/s** · **`66,805` tâches en file/s** · **`14,095` trames journal durables/s** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` |
| **Fiabilité à toute épreuve** | **`576` tests Rust réussis (`0` échec)** · **`5/5` contrôles de vol hors ligne** | `cargo test --lib --quiet && heav3ns-micro --flight` |
| **Zéro dégradation architecturale** | **`97.01%` de stabilité souveraine · `100.0%` impeccable** sur `797` fichiers (`0` cycle) | Vérifié en continu par notre linter architectural |

---

## 🚀 Essayez en 30 secondes (aucune clé API requise)

### 1. Installez en 10 secondes

| Méthode d’installation souhaitée | Commande | Idéal pour |
| :--- | :--- | :--- |
| **Installateur en une ligne** | `curl -fsSL https://raw.githubusercontent.com/CardSorting/HEAV3NS-MICRO/main/bin/install.sh \| sh` | Mise en route la plus rapide (`--app` installe aussi l’app Mac) |
| **Homebrew (macOS)** | `brew install --cask` [`packaging/homebrew/heav3ns-code.rb`](../../packaging/homebrew/heav3ns-code.rb) | Mises à jour gérées sur macOS et désinstallation propre |
| **Compiler l’app Mac (DMG)** | `npm run release:dmg` → [`bin/release-app.mjs`](../../bin/release-app.mjs) | Build bureau natif Swift/AppKit signé |
| **Cargo (depuis les sources)** | `cargo install --path .` | Développeurs Rust, Linux et contributeurs |

### 2. Vos 3 premières commandes

| Étape | Objectif | Commande | Ce qui se passe |
| :---: | :--- | :--- | :--- |
| **1** | **Faire un essai sans clé** | `heav3ns-micro demo` | Vous guide pas à pas à travers les brouillons au crayon, `/diff` et `/undo` instantané — aucun compte ni clé API requis |
| **2** | **Connecter l’IA de votre choix** | `heav3ns-micro init` | Choisissez parmi **65+ fournisseurs**, Ollama local (`$0`), ou connectez-vous avec votre abonnement ChatGPT |
| **3** | **Ouvrir votre cockpit** | `heav3ns-micro` *(ou `cd native && swift run`)* | Lance le cockpit terminal interactif ou l’application macOS native AppKit |

### 3. Progressez à votre rythme (échelle d’adoption en 4 étapes)

```mermaid
flowchart LR
  S1["1. Essayer hors ligne (demo · --flight)"] --> S2["2. Lecture seule (Shift+Tab -> Plan · /context)"]
  S2 --> S3["3. Aperçu et annulation (/vfs · /diff · /commit · /undo)"]
  S3 --> S4["4. Essaims et contrôle d’écran (/legion · /spatial · mcp)"]
```

| Quand vous voulez… | Touche ou commande | Voyez-le comme… |
| :--- | :--- | :--- |
| **Ajuster le degré de liberté de l’IA** | `Shift+Tab` ou `/mode` | Tourner un variateur de sécurité à 5 crans |
| **Voir le nombre exact de jetons avant envoi** | `/context` ou `heav3ns-micro preview-request` | Vérifier la jauge de carburant avant le décollage |
| **Relire les ébauches avant d’enregistrer** | `/vfs`, `/diff`, `/commit` | Contrôler votre esquisse au crayon avant de la passer à l’encre |
| **Annuler un tour instantanément** | `/undo` ou `/restore` | Appuyer sur le bouton rembobinage de la machine à remonter le temps |
| **Changer de modèle d’IA en plein échange** | `/models` ou `heav3ns-micro providers` | Changer de moteur en plein vol à 0% de marge |
| **Lancer des assistants parallèles ou piloter l’écran** | `/legion`, `/spatial`, `heav3ns-micro mcp` | Envoyer une équipe de spécialistes ou des mains gantées |
| **Vérifier l’état du système et libérer du disque** | `heav3ns-micro doctor` · `heav3ns-micro sweep --dry-run` | Lancer une visite pré-vol d’une seconde |

---

## 🧰 Pour les mainteneurs : une architecture propre en 5 minutes

Que vous souhaitiez auditer le fonctionnement du moteur ou soumettre votre première PR, la base de code (`552` modules Rust + `172` modules Swift) est organisée comme une **cuisine bien tenue** où chaque poste a un rôle précis et ne traverse jamais l’allée d’un autre poste :

```mermaid
flowchart TD
    UI["Salle à manger · src/ui/ (50 Rust) & native/ (172 Swift) — CLI, app Mac native, Stdio & MCP"]
    CORE["Chef de cuisine · src/core/ (180 Rust) — Boucle de tour, ordonnanceur Wavefront, bascule, essaims & CUA"]
    DOMAIN["Livre de recettes · src/domain/ (140 Rust) — Règles pures, types et ports d’interface (0 % E/S disque/réseau)"]
    INFRA["Fourneaux et garde-manger · src/infrastructure/ (106 Rust) — HTTP, OAuth, coffre d’annulation, WAL de file & IPC macOS"]
    PLUMBING["Couteaux et préparation · src/plumbing/ (74 Rust) — Analyseurs sans état, maths, Seatbelt & règles de sécurité"]

    UI -->|"commandes et intention utilisateur"| CORE
    CORE -->|"orchestre des contrats purs"| DOMAIN
    INFRA -->|"implémente les ports du domaine"| DOMAIN
    CORE --> PLUMBING
    INFRA --> PLUMBING
```

### Carte « Où va mon code ? » en 10 secondes

```mermaid
flowchart LR
    New["Nouveau code ou correctif"] --> Q1{"Maths pures, analyseur,<br/>ou règle de sécurité ?"}
    Q1 -- "Oui" --> P["src/plumbing/<br/>(sans état, 0 import montant)"]
    Q1 -- "Non" --> Q2{"Type de données pur ou<br/>contrat d’interface (0 % E/S) ?"}
    Q2 -- "Oui" --> D["src/domain/<br/>(<= 3 structs par fichier)"]
    Q2 -- "Non" --> Q3{"Disque, HTTP, OAuth,<br/>WAL, ou IPC macOS ?"}
    Q3 -- "Oui" --> I["src/infrastructure/<br/>(implémente un port du domaine)"]
    Q3 -- "Non" --> Q4{"Flux de travail, cache,<br/>bascule, ou logique d’essaim ?"}
    Q4 -- "Oui" --> C["src/core/<br/>(dialogue via les ports du domaine)"]
    Q4 -- "Non" --> U["src/ui/ ou native/<br/>(CLI · MCP · App Mac)"]
```

### 5 exercices pratiques sans clé API (vérifiez chaque garantie localement)

| # | Ce que vous allez prouver | Commande à exécuter | Ce que vous allez observer |
| :---: | :--- | :--- | :--- |
| **1** | **Fiabilité hors ligne de bout en bout** | `heav3ns-micro --flight` | `5/5 PASS (100%)` : modifications multi-étapes, auto-correction d’arguments erronés, nouvelle tentative et annulation |
| **2** | **Brouillon au crayon sûr et annulation instantanée** | `heav3ns-micro demo` | Visite interactive guidée des outils, de `/diff` et du retour arrière sans aucune clé API |
| **3** | **Vitesse parallèle 3.65× + sécurité d’audit** | `heav3ns-micro work-bench --items 6` | `52 ms` en front d’onde contre `190 ms` en file d’attente + reprise sur panne (`auditChainHealthy: true`) |
| **4** | **Sécurité sous-microseconde et débit de file** | `heav3ns-micro queue-bench && heav3ns-micro resilience-bench` | `66,805` ajouts/s, `5.49M` contrôles budget/s, `14,095` trames WAL CRC32 durables/s |
| **5** | **Suite complète unitaire et adversariale Rust** | `cargo test --lib --quiet` | **`576 passed, 0 failed`** couvrant chaque anneau de sécurité, bascule et reprise après crash |

### « Attendez — pourquoi m’a-t-il arrêté ? » (Décodeur amical des garde-fous)

| Ce qui s’est passé | Pourquoi il s’est arrêté (pour vous protéger) | Solution en 1 étape |
| :--- | :--- | :--- |
| **Édition bloquée en mode `Plan`** | `Plan` est un mode d’exploration strict « regarder sans toucher » | Appuyez sur `Shift+Tab` pour passer à `Accept Edits` ou `Auto-Review` |
| **`.env` / `~/.ssh` / `~/.aws` bloqués** | Le garde des secrets empêche vos identifiants privés de quitter votre machine | Inspectez vous-même les fichiers secrets localement ou fournissez des données fictives |
| **Édition rejetée pour « lecture périmée »** | Le fichier a changé sur disque depuis la dernière lecture de l’IA (aucun écrasement !) | Laissez l’IA relire le fichier à jour, ou lancez `/undo` si c’est inattendu |
| **Chemin hors du projet refusé** | Le confinement empêche les évasions par `../` ou liens symboliques hors de l’espace de travail | Gardez les fichiers cibles à l’intérieur de votre dossier de travail actif |
| **Clic à l’écran signalé sans changement** | La double vérification a constaté que l’interface n’a pas réagi (ex. fenêtre surgissante) | Fermez la boîte de dialogue bloquante ou laissez l’agent récupérer proprement |

---

## 🧩 Comment des équipes et développeurs réels adoptent `HEAV3NS-MICRO`

| Qui l’adopte | Scénario du quotidien | Meilleure façon de l’utiliser |
| :--- | :--- | :--- |
| **Développeurs solo et indépendants** | Construire des fonctionnalités et refactoriser vite sans payer `$20+/mo` pour une surcouche Electron | `MEOWACC-VS` Classic (`$0` dans VS Code) ou la CLI `heav3ns-micro` |
| **Startups et studios produit** | Équiper 5 à 15 ingénieurs de cockpits natifs rapides et d’essaims parallèles sur une facture forfaitaire unique | `MEOWACC` Mac natif (`$39/mo` Small Studio pour 15 postes) |
| **QA et automatisation bureau** | Automatiser de façon fiable des parcours navigateur et macOS sans scripts fragiles à `8.5 s` | CUA Mac natif (vision `13.45 ms`) ou `heav3ns-micro mcp` (`29` outils) |
| **Équipes orientées sécurité et hors réseau** | Exécuter des modèles locaux (Ollama/vLLM) sur du code sensible sans aucun appel réseau sortant | `heav3ns-micro --local-only --provider ollama` |
| **Mainteneurs open source** | Garder les grands dépôts propres, prévisibles et accueillants pour les nouveaux contributeurs | `cargo test --lib`, `heav3ns-micro --flight` et `heav3ns-micro doctor` |
| **Intégrateurs d’outils et d’éditeurs** | Embarquer un moteur d’agent déterministe et confiné dans des IDE existants ou des pipelines CI | `heav3ns-micro mcp` (JSON-RPC 2.0) ou `heav3ns-micro stdio` |

---

## Licence

Distribué sous licence **Apache License, Version 2.0**. Consultez [`LICENSE`](../../LICENSE) pour les conditions complètes.
