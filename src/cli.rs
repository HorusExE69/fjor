//! Command-line argument parsing for `fjor`.
//!
//! Pure parser supporting URLs, `-n`/`--new-window`, dynamic `--<preset>` flags
//! discovered from `presets/*.toml`, `--bench`, `--check <file>`, `--help`, and
//! `--version`. Unknown flags fail cleanly so `main` exits with code 2.

use std::path::PathBuf;

/// Action resolved from CLI arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliAction {
    Launch(LaunchArgs),
    CheckFile(PathBuf),
    DumpApi,
    ShowHelp,
    ShowVersion,
}

/// Parameters for launching or forwarding to a running Fjør window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchArgs {
    pub urls: Vec<String>,
    pub new_window: bool,
    pub preset: Option<String>,
    pub bench: bool,
}

/// Parses raw CLI arguments (excluding argv[0]) given the available preset names.
pub fn parse(args: &[String], available_presets: &[String]) -> Result<CliAction, String> {
    let mut launch = LaunchArgs::default();
    let mut index = 0;

    while index < args.len() {
        let arg = &args[index];
        match arg.as_str() {
            "-h" | "--help" => return Ok(CliAction::ShowHelp),
            "-V" | "--version" => return Ok(CliAction::ShowVersion),
            "--dump-api" => return Ok(CliAction::DumpApi),
            "-n" | "--new-window" => launch.new_window = true,
            "--bench" => launch.bench = true,
            "--check" => {
                let Some(path) = args.get(index + 1) else {
                    return Err("l'option --check attend un chemin de fichier".into());
                };
                return Ok(CliAction::CheckFile(PathBuf::from(path)));
            }
            "--preset" => {
                let Some(name) = args.get(index + 1) else {
                    return Err("l'option --preset attend un nom de preset".into());
                };
                if launch.preset.is_some() {
                    return Err("un seul preset à la fois est accepté".into());
                }
                if !available_presets.iter().any(|candidate| candidate == name) {
                    return Err(format!("preset inconnu : « {name} »"));
                }
                launch.preset = Some(name.clone());
                index += 1;
            }
            flag if flag.starts_with("--") => {
                let preset_name = &flag[2..];
                if available_presets
                    .iter()
                    .any(|candidate| candidate == preset_name)
                {
                    if launch.preset.is_some() {
                        return Err("un seul preset à la fois est accepté".into());
                    }
                    launch.preset = Some(preset_name.to_string());
                } else {
                    return Err(format!("option inconnue : {flag}"));
                }
            }
            flag if flag.starts_with('-') => {
                return Err(format!("option inconnue : {flag}"));
            }
            url => launch.urls.push(url.to_string()),
        }
        index += 1;
    }

    Ok(CliAction::Launch(launch))
}

/// French CLI help text printed for `--help` and on unknown flags.
pub fn help_text(available_presets: &[String]) -> String {
    let mut text = String::from(
        "Fjor — navigateur web léger, rapide et modulaire\n\n\
         Utilisation :\n\
         \x20 fjor [options] [url...]\n\n\
         Options :\n\
         \x20 -n, --new-window     Ouvrir une nouvelle fenêtre sans réutiliser l'instance\n\
         \x20 --preset <nom>       Appliquer un preset depuis presets/<nom>.toml\n\
         \x20 --check <fichier>    Vérifier un fichier TOML ou une extension Lua\n\
         \x20 --dump-api           Afficher les définitions LuaLS de l'API fjor.*\n\
         \x20 --bench              Mesurer les performances et quitter\n\
         \x20 -h, --help           Afficher cette aide\n\
         \x20 -V, --version        Afficher la version\n",
    );

    if !available_presets.is_empty() {
        text.push_str("\nPresets disponibles :\n");
        for name in available_presets {
            text.push_str(&format!("  --{name}\n"));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{CliAction, LaunchArgs, parse};

    #[test]
    fn unknown_flag_returns_an_error() {
        let err = parse(&["--nope".into()], &["classic".into()]).unwrap_err();
        assert!(err.contains("--nope"));
    }

    #[test]
    fn dynamic_preset_flag_and_urls_are_parsed() {
        let action = parse(
            &["--classic".into(), "-n".into(), "https://servo.org".into()],
            &["classic".into(), "sidebar".into()],
        )
        .expect("parse args");

        assert_eq!(
            action,
            CliAction::Launch(LaunchArgs {
                urls: vec!["https://servo.org".into()],
                new_window: true,
                preset: Some("classic".into()),
                bench: false,
            })
        );
    }

    #[test]
    fn two_presets_at_once_are_rejected() {
        let err = parse(
            &["--classic".into(), "--sidebar".into()],
            &["classic".into(), "sidebar".into()],
        )
        .unwrap_err();
        assert!(err.contains("un seul preset"));
    }
}
