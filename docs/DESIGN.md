# Fjor : décisions de conception

Ce document fixe ce qui a été décidé avant et pendant la construction de **Fjor** (`fjor`), le deuxième outil de la suite Feather (session de cadrage du 2 décembre 2026). Toute nouvelle décision importante s'ajoute ici avec sa date.

## Objectif

Un navigateur web pour l'usage quotidien, dans l'esprit de Feather, avec trois priorités :

1. **Légèreté et vitesse.** Des objectifs chiffrés stricts, mesurés avant d'ajouter des fonctionnalités.
2. **Personnalisation complète.** Disposition (`feather`, `classic`, `sidebar`), modes d'onglets, raccourcis, thèmes (compatibles avec ceux de Feather), bangs de recherche et réglages se modifient à la fois dans les fichiers TOML et dans l'interface.
3. **Modularité.** Un module par responsabilité, une logique pure testable sans fenêtre, et une isolation stricte entre l'interface et le moteur de rendu.

## Technique

| Sujet | Décision |
|---|---|
| Langage et interface | Rust 2024 natif avec [gpui](https://www.gpui.rs/), via [gpui-kit](https://crates.io/crates/gpui-kit) figé (`=0.11.0`) ; icônes Lucide embarquées via `icon_assets!` + emblème Feather/Verdant (`assets/fjor.svg`, `assets/fjor-256.png`) |
| Moteur de rendu web | **WebView système par défaut** via `gpui-webview = "=0.11.0"` (`lb-wry` : WebKitGTK 4.1 sur Linux, WKWebView sur macOS, WebView2 sur Windows) ; options configurables **`gecko`** (Firefox/Gecko dans un profil Fjor isolé) et **`servo`** (`fjor-renderer`, Servo 0.8.0) |
| Protocole interne | `fjor-protocol` : commandes et événements JSON par ligne sur stdin/stdout ; trames BGRA échangées via fichiers mémoire partagée par onglet |
| Bloqueur de publicités | Natif en Rust (`src/adblock.rs`), branché sur `with_navigation_handler` (WebView) et `load_web_resource` (`fjor-renderer`) |
| Extensions Lua | Lua 5.4 sandboxé via `mlua` (`0.10`, vendored), rechargées à chaud (`extensions/*.lua`), API versionnée `fjor.*` (`bonjourr.lua` et `zen_transparent.lua` inclus par défaut) |
| Plateformes | Linux (glibc 2.35 / Ubuntu 22.04), macOS (universel arm64 + x86_64) et Windows, y compris tous les postes de 42 |
| Distribution | Binaires compilés par GitHub Actions (`fjor` + `fjor-renderer` côte à côte) |

### Décision du 2 décembre 2026 (après essai visuel) : bascule par défaut vers la WebView système + option Gecko

**Constat après essai réel :** la WebView Servo logicielle offscreen (`SoftwareRenderingContext` + transfert de trames) offrait une qualité de rendu et une réactivité insuffisantes à l'usage réel.

**Décision retenue (`[engine] backend = "system" | "gecko" | "servo"`) :**
- **`system` (défaut) :** `gpui-webview = "=0.11.0"` (`lb-wry` : WebKitGTK 4.1 sur Linux X11/XWayland, WKWebView sur macOS, WebView2 sur Windows). Rendu natif fluide, polices nettes, DevTools intégrés ; sur Linux, `WEBKIT_DISABLE_DMABUF_RENDERER=1` est positionné par défaut au démarrage (sauf surcharge utilisateur) pour éviter le rendu noir de WebKitGTK 2.42+ sous XWayland/Hyprland. Sur les postes 42 Ubuntu 22.04 (qui n'ont que `webkit2gtk-4.0`), `tools/remote-build.sh release-42` embarque les bibliothèques `webkit2gtk-4.1` / `libsoup-3.0` et les processus `WebKit*Process` d'Ubuntu 22.04 dans `target/release-42/lib/` (`RPATH=$ORIGIN/lib` + chemin relatif).
- **`gecko` :** utilise le moteur Gecko système (`firefox`, `librewolf`, `waterfox` ou `gecko_binary` / `FJOR_GECKO_BIN`) dans un profil dédié `<data_dir>/fjor/gecko-profile` synchronisé avec le thème sombre/clair de Fjor, tout en passant par les bangs et le bloqueur de Fjor (Mozilla ne publie pas de bibliothèque `libxul` intégrable pour le bureau Linux/macOS/Windows).
- **`servo` :** conservé en option via le processus fils isolé `fjor-renderer` (`servo = "=0.8.0"`).

### Décision du 3 décembre 2026 : extensions Lua, Bonjourr, Zen Transparent, transparence et icônes Feather

- **Extensions Lua (`src/extensions.rs`, `mlua = "0.10"`, Lua 5.4 vendored) :**
  - Exécution sandboxée (`table`, `string`, `math`, `utf8` uniquement) exposant `fjor.api_version`, `fjor.theme`, `fjor.backdrop`, `fjor.language`, `register_extension`, `inject_css`, `inject_js`, `register_newtab_html`, `register_command`, `on_navigate`.
  - Validées hors interface par `fjor --check <fichier.lua>` et documentées par `fjor --dump-api` (format LuaLS `---@meta`).
  - Deux extensions fournies et activées par défaut dans `<config_dir>/extensions/` : **`bonjourr.lua`** (écran nouvel onglet minimaliste relié au thème et à la recherche/bangs de Fjor) et **`zen_transparent.lua`** (arrière-plan de page transparent inspiré de Zen Browser lorsque `[ui] backdrop != "opaque"`).
- **Transparence & synchronisation du thème WebView :**
  - `[ui] backdrop` accepte `"opaque"`, `"transparent"`, `"acrylic"`, `"frosted"` et `"mica"` (mappés vers `WindowBackgroundAppearance` + surfaces GPUI alpha via `surface_bg` et `backdrop_opacity`).
  - `[ui] theme_webview = true` injecte les variables CSS `--fjor-*`, `color-scheme`, barres de défilement, curseur et sélection dans les WebViews ; le thème `Verdant` est aligné sur la palette prune/menthe/sakura/lavande exacte de Feather (`#1b1720`, `#a8dcc5`, `#f2a7c3`).
- **Icônes Lucide, curseur clignotant et correction du carré transparent en haut à gauche :**
  - `src/assets.rs` reprend le motif `icon_assets!` de Feather pour n'embarquer que les icônes Lucide SVG utilisées par Fjor (sans les 7 Mo du catalogue complet) ainsi que le logo couleur Feather/Verdant (`assets/fjor.svg` + `assets/fjor-256.png`).
  - `[ui] cursor_blink = true` anime le curseur des palettes et de la barre de recherche ; `.with_visible(false)` à la construction de la WebView empêche GTK/X11 d'afficher un carré non positionné à `(0, 0)` avant le premier `prepaint()` GPUI.

### Décision du 8 décembre 2026 : l'apparence de Feather

Fjor prend la direction artistique de Feather, pour que les deux outils de la suite se reconnaissent :

- **Thèmes :** le format de Feather (celui de gpui-kit, `ThemeConfig`, en TOML) et le fichier Verdant de Feather tel quel (`assets/themes/verdant.toml`, un test vérifie que c'est lui). Le thème est appliqué à gpui-kit (`Theme::change`), donc les champs, boutons et menus suivent ; les couleurs propres à Fjor (`ThemePalette`) sont lues dans ce thème au lieu d'être écrites en dur. `Dark` et `Light` sont les thèmes sombre et clair de gpui-kit, comme `dark` et `light` dans Feather. Un thème de Feather marche dans Fjor et inversement. La copie `themes/verdant.toml` écrite par les versions précédentes (l'ancien format à 15 couleurs) est remplacée si elle n'a pas été modifiée.
- **Icône :** la plume de Feather, en bleu ciel Verdant (`#a8d8e8`) au lieu de menthe.
- **Cadre :** la barre de titre de Feather (le `TitleBar` de gpui-kit : nom de la page en petit et en gris, boutons de fenêtre) dans toutes les dispositions quand Fjor dessine son cadre ; les boutons de fenêtre maison de la barre latérale et de la barre d'onglets sont retirés.
- **Barre d'onglets** (`feather`, `classic`) : 32 px, onglets carrés de toute la hauteur séparés par un trait, comme les onglets de Feather.
- **Barre latérale :** comme un panneau de Feather : fond de la fenêtre, bandeau de 32 px avec l'onglet « Onglets » et les boutons de navigation ; l'onglet actif est dessiné comme le fichier ouvert dans l'explorateur de Feather (fond clair, contour et barre à gauche dans la couleur principale du thème).
- **Barre d'état :** 22 px, toujours là comme celle de Feather (lien survolé, erreur, chargement, preset) ; comme sa hauteur ne change jamais, elle ne redimensionne pas la page.

### Décision d'architecture du 2 décembre 2026 : séparation en deux processus (`fjor` + `fjor-renderer`)

**Constat :** lors de la première résolution de dépendances, `gpui-kit = "=0.11.0"` requiert `zed-font-kit` → `freetype-sys ^0.20`, tandis que `servo = "=0.8.0"` requiert `servo-fonts` → `freetype-sys ^0.23`. Cargo interdit deux versions majeures d'une crate déclarant `links = "freetype"` dans un même graphe de liaison.

**Alternatives rejetées :**
- Patcher `zed-font-kit` ou `servo-fonts` dans `vendor/` : fragile face aux différences d'ABI C, impose de relinker tout SpiderMonkey/Servo à chaque modification d'interface, et laisse GPUI (Vulkan/wgpu) et Servo partager le même processus.

**Décision retenue :** séparer l'interface (`fjor`, racine) et le moteur Servo (`renderer/` → `fjor-renderer`) en deux paquets Cargo indépendants reliés par `protocol/` (`fjor-protocol`).
- Zéro patch dans `vendor/`, versions exactes figées (`gpui-kit = "=0.11.0"`, `servo = "=0.8.0"`).
- Isolation des plantages : un plantage d'onglet dans Servo ne ferme pas Fjor.
- Démarrage rapide de la fenêtre GPUI pendant que `fjor-renderer` initialise Servo en arrière-plan.
- Recompilation et tests d'interface en quelques secondes.

## Interface : trois dispositions configurables

La disposition se règle dans `settings.toml` (`[ui] layout`), dans un preset (`fjor --classic`, `fjor --sidebar`), ou directement depuis la page Réglages (`mod-,`) avec rechargement à chaud :

- **`feather` (par défaut) :** une seule barre fine en haut avec les onglets (`normal`, `compact` ou `collapsed`), pas de barre d'adresse permanente (tout passe par la palette `mod-l` / `mod-p`), découpage en panneaux côte à côte (`mod-\`, `mod-shift-\`), barre d'état de 22 px en bas.
- **`classic` :** barre d'onglets fine en haut + barre d'adresse/navigation compacte toujours visible (retour, suivant, recharger, champ URL avec indicateur de bang, compteur de blocages, favori).
- **`sidebar` :** barre latérale repliable à gauche ou à droite (style Arc/Zen) listant les onglets ouverts, barre supérieure réduite au minimum, barre d'adresse dans la barre latérale ou par la palette (`[ui] address_bar = "palette" | "bar"`).
- **Mode zen (`mod-k z`) :** masque tout l'habillage et laisse 100 % de la fenêtre à la page.

## Personnalisation

Le TOML porte les données, le Lua (étape 4) porte le comportement. Tous les fichiers sont relus deux fois par seconde et rechargés à chaud. En cas d'erreur de syntaxe, la dernière configuration valide est conservée et une erreur d'une ligne (fichier et numéro de ligne) s'affiche dans la barre d'état.

| Fichier | Rôle |
|---|---|
| `settings.toml` | Disposition, mode d'onglets, thème, animations, zoom, recherche & bangs, bloqueur de publicités |
| `keymap.toml` | Raccourcis (`mod` = Cmd sur macOS, Ctrl ailleurs) |
| `themes/*.toml` | Thèmes au format exact de Feather / `gpui-kit` (`ThemeConfig`), Verdant inclus |
| `presets/*.toml` | Surcharges partielles activées par `fjor --<nom>` |
| `extensions/*.lua` | Extensions Lua (étape 4) |

Variables d'environnement pour les tests et essais (jamais les vrais dossiers de l'utilisateur) : `FJOR_CONFIG_DIR`, `FJOR_STATE_DIR`, `FJOR_DATA_DIR`.

## Raccourcis par défaut

Vérifiés sans conflit GNOME (pas de `ctrl-alt-flèches`, `ctrl-shift-alt-flèches`, `alt-\``, `super-\``, `ctrl-alt-t`) et accessibles d'une main :

- `mod-t` / `mod-w` / `mod-shift-t` : nouvel onglet / fermer / rouvrir le dernier onglet fermé
- `mod-tab` / `mod-shift-tab` : onglet suivant / précédent
- `mod-l` : ouvrir la palette d'adresse ou donner le focus à la barre d'adresse
- `mod-p` / `mod-shift-p` : sélecteur rapide (onglets, favoris, historique) / palette de commandes
- `mod-\` / `mod-shift-\` : découper à droite / en dessous ; `mod-1`..`mod-4` : aller au panneau
- `alt-left` / `alt-right` / `mod-r` : retour / suivant / recharger
- `mod-f` / `mod-d` : rechercher dans la page / ajouter aux favoris
- `mod-b` / `mod-k z` / `mod-,` : basculer la barre latérale / mode zen / réglages
- `mod-=` / `mod--` / `mod-0` : zoom de la page

## Objectifs de performance

| Mesure | Objectif |
|---|---|
| Lancement à froid jusqu'à la première fenêtre utilisable | < 350 ms |
| Mémoire au repos (1 onglet vide) | < 180 Mo |
| Latence de frappe dans la palette / barre d'adresse (p99) | < 10 ms |
| Défilement en 4K | 60 images/s stables, pire image < 25 ms |
| Vérification du bloqueur (50 000 domaines) | < 0,5 ms par requête |
| Recherche historique + favoris + onglets (10 000 entrées) | < 20 ms |
| Passage d'URL à une instance déjà lancée | < 20 ms |

## Étapes

| # | Étape | Fin de l'étape |
|---|---|---|
| 0 | Mise en place : `fjor` + `protocol` + `renderer`, CI 3 systèmes, build distant `gaming` + Docker Ubuntu 22.04 | compile et passe les tests partout |
| 1 | Prototype Servo : rendu dans `WebViewport`, entrées clavier/souris/molette, `fjor --bench` | feu vert ou pivot sur les objectifs |
| 2 | Cœur navigateur : 3 dispositions (`feather`, `classic`, `sidebar`), modes d'onglets, splits, palette + bangs, config/thèmes/presets à chaud, réglages, historique, favoris, session, instance unique | utilisable au quotidien |
| 3 | Bloqueur de publicités et traqueurs (`load_web_resource`), recherche dans la page (`mod-f`) | navigation propre |
| 4 | Extensions Lua (`mlua`), `--check`, `--dump-api` | scriptable |
| 5 | Finitions : animations 60 fps, transparence, thème Verdant, écran nouvel onglet | — |
| 6 | Distribution : `install.sh`, releases GitHub Actions, synchro git, `README.md`, SKILL | installation en une commande |

## Développement et compilation distante

Sur un poste 42 (pas de sudo, home de 15 Go, glibc 2.35), deux options :
- **Compilation distante sur `ssh gaming`** (`~/TEMP/fjor`, 16 cœurs, Arch Linux glibc 2.44 + Docker) :
  - `sh tools/remote-build.sh test` : fmt + clippy + tests natifs rapides sur `gaming`.
  - `sh tools/remote-build.sh release-42` : compilation release dans un conteneur `ubuntu:22.04` (glibc 2.35), binaires copiés dans `target/release-42/`.
- **Compilation locale sur poste 42** via `/goinfre` : `sh tools/setup-42.sh` puis `. tools/env-42.sh`.

## Mesures

### Étapes 0–3 (WebView système, refonte Zen/VSCode, favicons, raccourcis WebView), 2 décembre 2026

Mesures prises sur un poste 42 Lyon (`z3r4p5.42lyon.fr`, Ubuntu 22.04 glibc 2.35), en build release (`target/release-42/fjor`, 40 Mo), avec `python3 tools/bench.py 5` (médiane de 5 lancements complets) :

| Mesure | Objectif | Mesuré | Statut |
|---|---|---|---|
| Lancement à froid → fenêtre X11 | < 350 ms | **126,2 ms** (p95 130,0 ms) | ✅ |
| Lancement à froid → page DOM `load` | < 800 ms | **307,1 ms** | ✅ |
| Mémoire UI (`fjor` VmRSS, page chargée) | < 180 Mo | **192,2 Mo** | ❌ (inclut `libwebkit2gtk-4.1` + GTK3) |
| Mémoire totale (UI + processus WebKit) | info | **405,9 Mo** | ℹ️ |
| Instance unique (passage d'URL) | < 20 ms | **15,5 ms** | ✅ |
| Bloqueur (50 000 règles) | < 500 µs | **0,50 µs** | ✅ |
| Recherche historique (10 000 entrées) | < 20 ms | **0,31 ms** | ✅ |
| Résolution bang | < 50 µs | **0,15 µs** | ✅ |
| Config + preset TOML | < 1000 µs | **11,59 µs** | ✅ |
| Sérialisation session (20 onglets) | < 500 µs | **1,51 µs** | ✅ |

## Risques connus

1. **Espace disque sur `gaming` (32 Go libres sur `/`) :** `debug = "line-tables-only"` dans les profils `dev` limite la taille des dossiers `target/`.
2. **Débit du transfert de trames BGRA en 4K :** l'étape 1 utilise des fichiers mémoire partagée par onglet ; si les mesures dépassent 25 ms/image, bascule vers une surface GPU zéro-copie avant l'étape 2.
3. **Compatibilité web de Servo 0.8.0 :** moteur Rust natif en évolution rapide ; version figée et mise à jour volontaire.
4. **Windows :** l'instance unique par socket Unix est réservée à Unix (`#[cfg(unix)]`) ; repli multi-fenêtre sur Windows en attendant les tubes nommés.
