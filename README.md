# Fjor

Navigateur web léger, rapide et modulaire en Rust, deuxième outil de la suite **Feather**.
L'interface est dessinée avec **gpui** (`gpui-kit = "=0.11.0"`, `gpui-fast`) et le rendu web utilise par défaut la **WebView système** (`gpui-webview` : WebKitGTK sur Linux, WKWebView sur macOS, WebView2 sur Windows), avec des options pour **Gecko** (Firefox) et **Servo** (`fjor-renderer`) réglables dans `settings.toml` ou dans les Réglages (`Ctrl+,`).

## Fonctionnalités

- **Trois dispositions configurables à chaud** (dans `settings.toml`, via un preset ou dans les réglages `Ctrl+,` / `Cmd+,`) :
  - `zen` (`sidebar`, par défaut) : barre latérale repliable à gauche ou à droite avec favicons, bouton de copie rapide de l'URL et boutons de fenêtre intégrés sans barre système GNOME.
  - `feather` : une seule barre fine en haut avec les onglets (`normal`, `compact` ou `collapsed`), palette unifiée (`Ctrl+L` / `Ctrl+P` / `Ctrl+Shift+P`).
  - `classic` : barre d'onglets fine + barre d'adresse et de navigation toujours visible.
- **Extensions Lua (`extensions/*.lua`)** : moteur Lua 5.4 rechargé à chaud (`--check`, `--dump-api`), avec **Bonjourr** (nouvel onglet épuré) et **Zen Transparent** activés par défaut.
- **Transparence & thème WebView** : modes `opaque`, `transparent`, `acrylic`, `frosted` et `mica` (`[ui] backdrop`), thèmes `Dark`, `Light` et `Verdant` synchronisés jusque dans les pages web. Les thèmes ont le format de ceux de Feather (un thème de Feather marche dans Fjor) et l'interface reprend l'apparence de Feather (barre de titre, onglets, barre d'état, icône).
- **OpSec, Recherche & Réseau** : bloqueur de publicités et de traqueurs, mode incognito WebView, HTTPS uniquement, suppression des paramètres de suivi, blocage WebRTC, anti-empreinte, proxy HTTP/SOCKS5/Tor, DNS chiffré (DoH) et détection VPN.
- **Multi-langue (`fr`, `en`, `es`, `de`)**, **curseur clignotant**, **découpage en panneaux** (`Ctrl+\`), **reprise de session** et **instance unique**.

## Raccourcis principaux

`mod` vaut `Cmd` sur macOS et `Ctrl` ailleurs. Tout est modifiable dans `keymap.toml`.

| Action | Raccourci |
|---|---|
| Nouvel onglet / Fermer / Rouvrir | `mod-t` / `mod-w` / `mod-shift-t` |
| Onglet suivant / précédent | `mod-tab` / `mod-shift-tab` |
| Adresse, recherche ou `!bang` | `mod-l` |
| Recherche rapide (onglets, favoris, historique) | `mod-p` |
| Palette de commandes | `mod-shift-p` |
| Découper à droite / en dessous | `mod-\` / `mod-shift-\` |
| Changer de disposition | `mod-shift-l` |
| Basculer la barre latérale | `mod-b` |
| Mode zen | `mod-shift-z` |
| Activer / désactiver le bloqueur | `mod-shift-b` |
| Rechercher dans la page / Favori | `mod-f` / `mod-d` |
| Zoom + / − / 100 % | `mod-=` / `mod--` / `mod-0` |
| Réglages | `mod-,` |

## Emplacement des fichiers

| Dossier | Contenu | Variable de surcharge |
|---|---|---|
| Configuration (`~/.config/fjor`) | `settings.toml`, `keymap.toml`, `bookmarks.toml`, `themes/*.toml`, `presets/*.toml`, `extensions/*.lua` | `FJOR_CONFIG_DIR` |
| État (`~/.local/state/fjor`) | `session.json`, `history.jsonl` | `FJOR_STATE_DIR` |
| Données (`~/.local/share/fjor`) | `blocklists/*.txt` | `FJOR_DATA_DIR` |

Pour tester sans toucher à votre configuration personnelle :

```sh
FJOR_CONFIG_DIR=/tmp/fjor-test/cfg \
FJOR_STATE_DIR=/tmp/fjor-test/state \
FJOR_DATA_DIR=/tmp/fjor-test/data \
./target/release-42/fjor https://example.com
```

## Compilation et tests

### Avec le poste distant `ssh gaming` (recommandé sur poste 42)

```sh
# Formater, vérifier avec clippy et lancer tous les tests
sh tools/remote-build.sh test-all

# Compiler les binaires release compatibles glibc 2.35 (Ubuntu 22.04 / postes 42)
sh tools/remote-build.sh release-42

# Lancer les benchmarks sur le binaire compilé
python3 tools/bench.py
```

### Localement sur un poste 42 (via `/goinfre`)

```sh
sh tools/setup-42.sh   # une fois par poste
. tools/env-42.sh      # dans chaque nouveau terminal
cargo test
```

## Limites connues

- **Linux / WebView système :** WebKitGTK s'intègre via X11 ou XWayland (`WindowingModes::X11`). Sur les postes 42 Ubuntu 22.04, les bibliothèques `webkit2gtk-4.1` et `WebKit*Process` sont fournies dans `target/release-42/lib/` (aucun `sudo` requis).
- **Option Gecko :** Mozilla ne fournit pas de bibliothèque Gecko intégrable sur bureau ; l'option `backend = "gecko"` lance donc le binaire Firefox/Gecko du système dans un profil Fjor isolé (`<data_dir>/fjor/gecko-profile`).
- **Option Servo :** moteur Rust natif optionnel (`fjor-renderer`, compilé via `release-42-full`).
- L'instance unique par socket Unix est active sur Linux et macOS (pas encore sous Windows).
