//! Multi-language UI catalog for Fjor (`fr`, `en`, `es`, `de`), matching the Feather suite.
//!
//! Keeps every user-facing label minimal and free of explanatory bloat across all 4 languages.

use serde::{Deserialize, Serialize};

/// Supported interface languages (Feather suite standard).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Fr,
    En,
    Es,
    De,
}

impl Language {
    /// All supported languages in display order.
    pub const ALL: [Self; 4] = [Self::Fr, Self::En, Self::Es, Self::De];

    /// Serialized TOML identifier (`"fr"`, `"en"`, `"es"`, `"de"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::En => "en",
            Self::Es => "es",
            Self::De => "de",
        }
    }

    /// Native display name for the language selector.
    pub fn label(self) -> &'static str {
        match self {
            Self::Fr => "Français",
            Self::En => "English",
            Self::Es => "Español",
            Self::De => "Deutsch",
        }
    }
}

/// Translates a stable UI string key into the active [`Language`].
pub fn tr(lang: Language, key: &str) -> &'static str {
    match key {
        // Common & Tabs
        "new_tab_title" => match lang {
            Language::Fr => "Nouvel onglet",
            Language::En => "New tab",
            Language::Es => "Nueva pestaña",
            Language::De => "Neuer Tab",
        },
        "pane_prefix" => match lang {
            Language::Fr => "Panneau",
            Language::En => "Pane",
            Language::Es => "Panel",
            Language::De => "Bereich",
        },
        "search_short" => match lang {
            Language::Fr => "Rechercher…",
            Language::En => "Search…",
            Language::Es => "Buscar…",
            Language::De => "Suchen…",
        },
        "address_placeholder" => match lang {
            Language::Fr => "Adresse ou recherche…",
            Language::En => "Address or search…",
            Language::Es => "Dirección o búsqueda…",
            Language::De => "Adresse oder Suche…",
        },
        "newtab_search_placeholder" => match lang {
            Language::Fr => "Rechercher ou !bang…",
            Language::En => "Search or !bang…",
            Language::Es => "Buscar o !bang…",
            Language::De => "Suche oder !bang…",
        },
        "palette_url_placeholder" => match lang {
            Language::Fr => "Adresse, recherche, !bang…",
            Language::En => "Address, search, !bang…",
            Language::Es => "Dirección, búsqueda, !bang…",
            Language::De => "Adresse, Suche, !bang…",
        },
        "palette_quick_placeholder" => match lang {
            Language::Fr => "Onglets, favoris, historique…",
            Language::En => "Tabs, bookmarks, history…",
            Language::Es => "Pestañas, marcadores, historial…",
            Language::De => "Tabs, Lesezeichen, Verlauf…",
        },
        "palette_cmd_placeholder" => match lang {
            Language::Fr => "Commande…",
            Language::En => "Command…",
            Language::Es => "Comando…",
            Language::De => "Befehl…",
        },
        "find_placeholder" => match lang {
            Language::Fr => "Rechercher…",
            Language::En => "Find…",
            Language::Es => "Buscar…",
            Language::De => "Suchen…",
        },
        "find_prefix" => match lang {
            Language::Fr => "Recherche",
            Language::En => "Find",
            Language::Es => "Buscar",
            Language::De => "Suche",
        },
        "find_next" => match lang {
            Language::Fr => "Suivant",
            Language::En => "Next",
            Language::Es => "Siguiente",
            Language::De => "Weiter",
        },
        "link_copied" => match lang {
            Language::Fr => "Lien copié",
            Language::En => "Link copied",
            Language::Es => "Enlace copiado",
            Language::De => "Link kopiert",
        },
        "config_reloaded" => match lang {
            Language::Fr => "Configuration rechargée",
            Language::En => "Config reloaded",
            Language::Es => "Configuración recargada",
            Language::De => "Konfig neu geladen",
        },
        "bookmark_added" => match lang {
            Language::Fr => "Favori ajouté",
            Language::En => "Bookmark added",
            Language::Es => "Marcador añadido",
            Language::De => "Lesezeichen hinzugefügt",
        },
        "bookmark_removed" => match lang {
            Language::Fr => "Favori retiré",
            Language::En => "Bookmark removed",
            Language::Es => "Marcador quitado",
            Language::De => "Lesezeichen entfernt",
        },
        "restart_for_window_bar" => match lang {
            Language::Fr => "Redémarrage requis",
            Language::En => "Restart required",
            Language::Es => "Reinicio requerido",
            Language::De => "Neustart nötig",
        },
        "webview_reapplied" => match lang {
            Language::Fr => "Appliqué aux vues",
            Language::En => "Applied to views",
            Language::Es => "Aplicado a vistas",
            Language::De => "Auf Ansichten angewendet",
        },
        "loading_prefix" => match lang {
            Language::Fr => "Chargement",
            Language::En => "Loading",
            Language::Es => "Cargando",
            Language::De => "Laden",
        },
        "webview_unavailable" => match lang {
            Language::Fr => "WebView indisponible",
            Language::En => "WebView unavailable",
            Language::Es => "WebView no disponible",
            Language::De => "WebView nicht verfügbar",
        },
        "gecko_note" => match lang {
            Language::Fr => "Profil Gecko isolé",
            Language::En => "Isolated Gecko profile",
            Language::Es => "Perfil Gecko aislado",
            Language::De => "Isoliertes Gecko-Profil",
        },
        "open_in_gecko" => match lang {
            Language::Fr => "Ouvrir (Gecko)",
            Language::En => "Open (Gecko)",
            Language::Es => "Abrir (Gecko)",
            Language::De => "Öffnen (Gecko)",
        },
        "switch_to_system_webview" => match lang {
            Language::Fr => "WebView système",
            Language::En => "System WebView",
            Language::Es => "WebView sistema",
            Language::De => "System-WebView",
        },
        "servo_crashed" => match lang {
            Language::Fr => "Erreur Servo",
            Language::En => "Servo crashed",
            Language::Es => "Error Servo",
            Language::De => "Servo abgestürzt",
        },
        "reload_page" => match lang {
            Language::Fr => "Recharger",
            Language::En => "Reload",
            Language::Es => "Recargar",
            Language::De => "Neu laden",
        },

        // Settings header & tabs
        "settings_title" => match lang {
            Language::Fr => "Réglages",
            Language::En => "Settings",
            Language::Es => "Ajustes",
            Language::De => "Einstellungen",
        },
        "tab_general" => match lang {
            Language::Fr => "Général",
            Language::En => "General",
            Language::Es => "General",
            Language::De => "Allgemein",
        },
        "tab_keymaps" => match lang {
            Language::Fr => "Raccourcis",
            Language::En => "Keymaps",
            Language::Es => "Atajos",
            Language::De => "Tasten",
        },
        "tab_search" => match lang {
            Language::Fr => "Recherche",
            Language::En => "Search",
            Language::Es => "Búsqueda",
            Language::De => "Suche",
        },
        "tab_opsec" => match lang {
            Language::Fr => "OpSec",
            Language::En => "OpSec",
            Language::Es => "OpSec",
            Language::De => "OpSec",
        },
        "tab_network" => match lang {
            Language::Fr => "Réseau",
            Language::En => "Network",
            Language::Es => "Red",
            Language::De => "Netzwerk",
        },
        "tab_extensions" => match lang {
            Language::Fr => "Extensions",
            Language::En => "Extensions",
            Language::Es => "Extensiones",
            Language::De => "Erweiterungen",
        },

        // General tab labels
        "language" => match lang {
            Language::Fr => "Langue",
            Language::En => "Language",
            Language::Es => "Idioma",
            Language::De => "Sprache",
        },
        "render_engine" => match lang {
            Language::Fr => "Moteur",
            Language::En => "Engine",
            Language::Es => "Motor",
            Language::De => "Engine",
        },
        "engine_system" => match lang {
            Language::Fr => "Système",
            Language::En => "System",
            Language::Es => "Sistema",
            Language::De => "System",
        },
        "layout" => match lang {
            Language::Fr => "Disposition",
            Language::En => "Layout",
            Language::Es => "Diseño",
            Language::De => "Layout",
        },
        "layout_zen" => "Zen",
        "layout_classic" => match lang {
            Language::Fr => "Classique",
            Language::En => "Classic",
            Language::Es => "Clásico",
            Language::De => "Klassisch",
        },
        "window_chrome" => match lang {
            Language::Fr => "Fenêtre",
            Language::En => "Window",
            Language::Es => "Ventana",
            Language::De => "Fenster",
        },
        "hide_system_bar" => match lang {
            Language::Fr => "Sans barre",
            Language::En => "Borderless",
            Language::Es => "Sin barra",
            Language::De => "Rahmenlos",
        },
        "show_system_bar" => match lang {
            Language::Fr => "Barre système",
            Language::En => "System bar",
            Language::Es => "Barra sistema",
            Language::De => "Systemleiste",
        },
        "in_window_controls" => match lang {
            Language::Fr => "Boutons",
            Language::En => "Controls",
            Language::Es => "Controles",
            Language::De => "Schaltflächen",
        },
        "backdrop_label" => match lang {
            Language::Fr => "Transparence",
            Language::En => "Backdrop",
            Language::Es => "Fondo",
            Language::De => "Transparenz",
        },
        "backdrop_opaque" => match lang {
            Language::Fr => "Opaque",
            Language::En => "Opaque",
            Language::Es => "Opaco",
            Language::De => "Deckend",
        },
        "backdrop_transparent" => match lang {
            Language::Fr => "Transparent",
            Language::En => "Transparent",
            Language::Es => "Transparente",
            Language::De => "Transparent",
        },
        "backdrop_acrylic" => match lang {
            Language::Fr => "Acrylique",
            Language::En => "Acrylic",
            Language::Es => "Acrílico",
            Language::De => "Acryl",
        },
        "backdrop_frosted" => match lang {
            Language::Fr => "Givré",
            Language::En => "Frosted",
            Language::Es => "Esmerilado",
            Language::De => "Mattiert",
        },
        "backdrop_mica" => "Mica",
        "opacity_label" => match lang {
            Language::Fr => "Opacité",
            Language::En => "Opacity",
            Language::Es => "Opacidad",
            Language::De => "Deckkraft",
        },
        "theme_webview_label" => match lang {
            Language::Fr => "Thème WebView",
            Language::En => "WebView theme",
            Language::Es => "Tema WebView",
            Language::De => "WebView-Theme",
        },
        "cursor_blink_label" => match lang {
            Language::Fr => "Curseur clignotant",
            Language::En => "Cursor blink",
            Language::Es => "Cursor parpadeante",
            Language::De => "Cursor-Blinken",
        },
        "address_bar" => match lang {
            Language::Fr => "Adresse",
            Language::En => "Address bar",
            Language::Es => "Dirección",
            Language::De => "Adressleiste",
        },
        "addr_palette" => match lang {
            Language::Fr => "Palette",
            Language::En => "Palette",
            Language::Es => "Paleta",
            Language::De => "Palette",
        },
        "addr_permanent" => match lang {
            Language::Fr => "Permanente",
            Language::En => "Bar",
            Language::Es => "Barra",
            Language::De => "Leiste",
        },
        "sidebar_side" => match lang {
            Language::Fr => "Barre latérale",
            Language::En => "Sidebar",
            Language::Es => "Barra lateral",
            Language::De => "Seitenleiste",
        },
        "side_left" => match lang {
            Language::Fr => "Gauche",
            Language::En => "Left",
            Language::Es => "Izquierda",
            Language::De => "Links",
        },
        "side_right" => match lang {
            Language::Fr => "Droite",
            Language::En => "Right",
            Language::Es => "Derecha",
            Language::De => "Rechts",
        },
        "tabs_label" => match lang {
            Language::Fr => "Onglets",
            Language::En => "Tabs",
            Language::Es => "Pestañas",
            Language::De => "Tabs",
        },
        "tab_collapsed" => match lang {
            Language::Fr => "Replié",
            Language::En => "Collapsed",
            Language::Es => "Plegado",
            Language::De => "Eingeklappt",
        },
        "theme" => match lang {
            Language::Fr => "Thème",
            Language::En => "Theme",
            Language::Es => "Tema",
            Language::De => "Design",
        },
        "zoom" => "Zoom",

        // Keymaps tab
        "keymaps_hint" => "keymap.toml",
        "press_a_key" => match lang {
            Language::Fr => "Touche…",
            Language::En => "Key…",
            Language::Es => "Tecla…",
            Language::De => "Taste…",
        },
        "edit_btn" => match lang {
            Language::Fr => "Modifier",
            Language::En => "Edit",
            Language::Es => "Editar",
            Language::De => "Ändern",
        },
        "default_btn" => match lang {
            Language::Fr => "Défaut",
            Language::En => "Default",
            Language::Es => "Defecto",
            Language::De => "Standard",
        },
        "prev_page" => match lang {
            Language::Fr => "Précédent",
            Language::En => "Previous",
            Language::Es => "Anterior",
            Language::De => "Zurück",
        },
        "next_page" => match lang {
            Language::Fr => "Suivant",
            Language::En => "Next",
            Language::Es => "Siguiente",
            Language::De => "Weiter",
        },

        // Search tab
        "default_search_engine" => match lang {
            Language::Fr => "Moteur de recherche",
            Language::En => "Search engine",
            Language::Es => "Buscador",
            Language::De => "Suchmaschine",
        },
        "active_template" => match lang {
            Language::Fr => "Modèle",
            Language::En => "Template",
            Language::Es => "Plantilla",
            Language::De => "Vorlage",
        },
        "configured_bangs" => "Bangs",

        // OpSec tab
        "opsec_adblock" => match lang {
            Language::Fr => "Bloqueur de pubs",
            Language::En => "Ad blocker",
            Language::Es => "Bloqueador",
            Language::De => "Werbeblocker",
        },
        "opsec_incognito" => match lang {
            Language::Fr => "Incognito",
            Language::En => "Incognito",
            Language::Es => "Incógnito",
            Language::De => "Inkognito",
        },
        "opsec_https_only" => match lang {
            Language::Fr => "HTTPS uniquement",
            Language::En => "HTTPS-Only",
            Language::Es => "Solo HTTPS",
            Language::De => "Nur HTTPS",
        },
        "opsec_strip_tracking" => match lang {
            Language::Fr => "Nettoyage URL",
            Language::En => "Strip tracking",
            Language::Es => "Limpiar URL",
            Language::De => "Tracking entfernen",
        },
        "opsec_block_webrtc" => match lang {
            Language::Fr => "Bloquer WebRTC",
            Language::En => "Block WebRTC",
            Language::Es => "Bloquear WebRTC",
            Language::De => "WebRTC blockieren",
        },
        "opsec_fingerprint" => match lang {
            Language::Fr => "Anti-empreinte",
            Language::En => "Anti-fingerprint",
            Language::Es => "Antihuella",
            Language::De => "Anti-Fingerprint",
        },
        "opsec_autoplay" => match lang {
            Language::Fr => "Bloquer autoplay",
            Language::En => "Block autoplay",
            Language::Es => "Bloquear autoplay",
            Language::De => "Autoplay blockieren",
        },
        "opsec_user_agent" => "User-Agent",
        "enabled" => match lang {
            Language::Fr => "Activé",
            Language::En => "On",
            Language::Es => "Sí",
            Language::De => "An",
        },
        "disabled" => match lang {
            Language::Fr => "Désactivé",
            Language::En => "Off",
            Language::Es => "No",
            Language::De => "Aus",
        },

        // Network tab
        "network_vpn_status" => "VPN",
        "vpn_none_detected" => match lang {
            Language::Fr => "Aucun tunnel VPN",
            Language::En => "No VPN tunnel",
            Language::Es => "Sin túnel VPN",
            Language::De => "Kein VPN",
        },
        "vpn_guard_label" => match lang {
            Language::Fr => "Badge VPN",
            Language::En => "VPN badge",
            Language::Es => "Aviso VPN",
            Language::De => "VPN-Status",
        },
        "refresh_btn" => match lang {
            Language::Fr => "Actualiser",
            Language::En => "Refresh",
            Language::Es => "Actualizar",
            Language::De => "Aktualisieren",
        },
        "network_proxy_mode" => "Proxy",
        "proxy_direct" => match lang {
            Language::Fr => "Direct",
            Language::En => "Direct",
            Language::Es => "Directo",
            Language::De => "Direkt",
        },
        "network_proxy_endpoint" => match lang {
            Language::Fr => "Hôte & port",
            Language::En => "Host & port",
            Language::Es => "Host y puerto",
            Language::De => "Host & Port",
        },
        "network_dns" => "DNS (DoH)",
        "dns_system" => match lang {
            Language::Fr => "Système",
            Language::En => "System",
            Language::Es => "Sistema",
            Language::De => "System",
        },
        "apply_open_tabs" => match lang {
            Language::Fr => "Appliquer aux onglets",
            Language::En => "Apply to tabs",
            Language::Es => "Aplicar a pestañas",
            Language::De => "Auf Tabs anwenden",
        },

        // Extensions tab
        "reload_extensions" => match lang {
            Language::Fr => "Recharger",
            Language::En => "Reload",
            Language::Es => "Recargar",
            Language::De => "Neu laden",
        },
        "extensions_dir_empty" => match lang {
            Language::Fr => "Aucune extension Lua",
            Language::En => "No Lua extensions",
            Language::Es => "Sin extensiones Lua",
            Language::De => "Keine Lua-Erweiterungen",
        },

        // Palette badges
        "badge_bookmark" => match lang {
            Language::Fr => "Favori",
            Language::En => "Bookmark",
            Language::Es => "Marcador",
            Language::De => "Lesez.",
        },
        "badge_history" => match lang {
            Language::Fr => "Hist.",
            Language::En => "Hist.",
            Language::Es => "Hist.",
            Language::De => "Verl.",
        },
        "badge_tab" => match lang {
            Language::Fr => "Onglet",
            Language::En => "Tab",
            Language::Es => "Pestaña",
            Language::De => "Tab",
        },
        "badge_enter" => match lang {
            Language::Fr => "Entrée",
            Language::En => "Enter",
            Language::Es => "Intro",
            Language::De => "Enter",
        },
        "search_verb" => match lang {
            Language::Fr => "Rechercher",
            Language::En => "Search",
            Language::Es => "Buscar",
            Language::De => "Suchen",
        },

        _ => "",
    }
}

/// Returns the localized label for a catalog action ID (`new_tab`, `command_palette`, etc.).
pub fn action_label(lang: Language, action_id: &str) -> &'static str {
    match action_id {
        "new_tab" => match lang {
            Language::Fr => "Nouvel onglet",
            Language::En => "New tab",
            Language::Es => "Nueva pestaña",
            Language::De => "Neuer Tab",
        },
        "close_tab" => match lang {
            Language::Fr => "Fermer l'onglet",
            Language::En => "Close tab",
            Language::Es => "Cerrar pestaña",
            Language::De => "Tab schließen",
        },
        "reopen_tab" => match lang {
            Language::Fr => "Rouvrir l'onglet",
            Language::En => "Reopen tab",
            Language::Es => "Reabrir pestaña",
            Language::De => "Tab wiederherstellen",
        },
        "next_tab" => match lang {
            Language::Fr => "Onglet suivant",
            Language::En => "Next tab",
            Language::Es => "Pestaña siguiente",
            Language::De => "Nächster Tab",
        },
        "prev_tab" => match lang {
            Language::Fr => "Onglet précédent",
            Language::En => "Previous tab",
            Language::Es => "Pestaña anterior",
            Language::De => "Vorheriger Tab",
        },
        "open_url" => match lang {
            Language::Fr => "Barre d'adresse",
            Language::En => "Address bar",
            Language::Es => "Barra de dirección",
            Language::De => "Adressleiste",
        },
        "copy_url" => match lang {
            Language::Fr => "Copier le lien",
            Language::En => "Copy URL",
            Language::Es => "Copiar enlace",
            Language::De => "URL kopieren",
        },
        "quick_switch" => match lang {
            Language::Fr => "Recherche rapide",
            Language::En => "Quick switch",
            Language::Es => "Cambio rápido",
            Language::De => "Schnellwechsel",
        },
        "command_palette" => match lang {
            Language::Fr => "Palette de commandes",
            Language::En => "Command palette",
            Language::Es => "Paleta de comandos",
            Language::De => "Befehlspalette",
        },
        "toggle_sidebar" => match lang {
            Language::Fr => "Basculer la barre",
            Language::En => "Toggle bar",
            Language::Es => "Alternar barra",
            Language::De => "Leiste umschalten",
        },
        "go_back" => match lang {
            Language::Fr => "Précédent",
            Language::En => "Back",
            Language::Es => "Atrás",
            Language::De => "Zurück",
        },
        "go_forward" => match lang {
            Language::Fr => "Suivant",
            Language::En => "Forward",
            Language::Es => "Adelante",
            Language::De => "Vorwärts",
        },
        "reload" => match lang {
            Language::Fr => "Recharger",
            Language::En => "Reload",
            Language::Es => "Recargar",
            Language::De => "Neu laden",
        },
        "find_in_page" => match lang {
            Language::Fr => "Rechercher",
            Language::En => "Find",
            Language::Es => "Buscar",
            Language::De => "Suchen",
        },
        "toggle_bookmark" => match lang {
            Language::Fr => "Favori",
            Language::En => "Bookmark",
            Language::Es => "Marcador",
            Language::De => "Lesezeichen",
        },
        "split_right" => match lang {
            Language::Fr => "Scinder à droite",
            Language::En => "Split right",
            Language::Es => "Dividir derecha",
            Language::De => "Rechts teilen",
        },
        "split_down" => match lang {
            Language::Fr => "Scinder en bas",
            Language::En => "Split down",
            Language::Es => "Dividir abajo",
            Language::De => "Unten teilen",
        },
        "tab_1" => "Tab 1",
        "tab_2" => "Tab 2",
        "tab_3" => "Tab 3",
        "tab_4" => "Tab 4",
        "tab_5" => "Tab 5",
        "tab_6" => "Tab 6",
        "tab_7" => "Tab 7",
        "tab_8" => "Tab 8",
        "tab_last" => match lang {
            Language::Fr => "Dernier onglet",
            Language::En => "Last tab",
            Language::Es => "Última pestaña",
            Language::De => "Letzter Tab",
        },
        "cycle_layout" => match lang {
            Language::Fr => "Disposition suivante",
            Language::En => "Cycle layout",
            Language::Es => "Cambiar diseño",
            Language::De => "Layout wechseln",
        },
        "toggle_zen" => "Zen",
        "toggle_adblock" => match lang {
            Language::Fr => "Bloqueur de pubs",
            Language::En => "Ad blocker",
            Language::Es => "Bloqueador",
            Language::De => "Werbeblocker",
        },
        "open_settings" => match lang {
            Language::Fr => "Réglages",
            Language::En => "Settings",
            Language::Es => "Ajustes",
            Language::De => "Einstellungen",
        },
        "zoom_in" => "Zoom +",
        "zoom_out" => "Zoom −",
        "zoom_reset" => "Zoom 100%",
        "quit" => match lang {
            Language::Fr => "Quitter",
            Language::En => "Quit",
            Language::Es => "Salir",
            Language::De => "Beenden",
        },
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use crate::i18n::{Language, action_label, tr};
    use crate::keymap::ACTION_CATALOG;

    #[test]
    fn every_language_translates_settings_tabs_and_all_catalog_actions() {
        for lang in Language::ALL {
            for key in [
                "settings_title",
                "tab_general",
                "tab_keymaps",
                "tab_search",
                "tab_opsec",
                "tab_network",
                "tab_extensions",
                "backdrop_label",
                "backdrop_acrylic",
                "cursor_blink_label",
                "theme_webview_label",
                "link_copied",
                "hide_system_bar",
                "in_window_controls",
            ] {
                assert!(
                    !tr(lang, key).is_empty(),
                    "missing translation for {key} in {:?}",
                    lang
                );
            }

            for spec in ACTION_CATALOG {
                assert!(
                    !action_label(lang, spec.id).is_empty(),
                    "missing action translation for {} in {:?}",
                    spec.id,
                    lang
                );
            }
        }
        assert_ne!(
            tr(Language::Fr, "settings_title"),
            tr(Language::En, "settings_title")
        );
        assert_ne!(
            tr(Language::Es, "tab_keymaps"),
            tr(Language::De, "tab_keymaps")
        );
    }
}
