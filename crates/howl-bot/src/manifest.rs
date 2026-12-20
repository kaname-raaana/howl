//! `plugin.json`: what the plugin is, how to start it, and what it asks
//! the server for.

use std::fs;
use std::path::Path;

use howl_proto::{Command, Scopes, check_commands, valid_name};
use serde::Deserialize;
use serde_json::Value;

use crate::api::{self, API, SCOPES};

pub const FILE: &str = "plugin.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The bot's name, as `valid_name` holds.
    pub name: String,
    pub version: String,
    /// The program and its arguments, started in the plugin's directory.
    pub run: Vec<String>,
    pub scopes: Scopes,
    /// What the bot does and its commands, as `check_commands` holds them.
    pub about: String,
    pub commands: Vec<Command>,
}

#[derive(Deserialize)]
struct Raw {
    api: u64,
    name: String,
    version: String,
    run: Vec<String>,
    #[serde(default)]
    scopes: Vec<String>,
    #[serde(default)]
    gates: Vec<Value>,
    #[serde(default)]
    about: String,
    #[serde(default)]
    commands: Vec<RawCommand>,
}

#[derive(Deserialize)]
struct RawCommand {
    name: String,
    #[serde(default)]
    args: String,
    #[serde(default)]
    about: String,
}

/// The manifest in `dir`, or why the runner cannot start it.
pub fn read(dir: &Path) -> Result<Manifest, String> {
    let path = dir.join(FILE);
    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse(&text).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    let raw: Raw = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if raw.api != u64::from(API) {
        return Err(format!(
            "api {} is not supported; this runner supports api {API}",
            raw.api
        ));
    }
    if !raw.gates.is_empty() {
        return Err(format!(
            "gates are not supported in api {API}; leave \"gates\" empty"
        ));
    }
    if !valid_name(&raw.name) {
        return Err(format!("{:?} is not a valid name", raw.name));
    }
    if !valid_name(&raw.version) {
        return Err(format!("{:?} is not a valid version", raw.version));
    }
    if raw.run.first().is_none_or(String::is_empty) {
        return Err("\"run\" names no program".into());
    }
    let mut scopes = Scopes::NONE;
    for name in &raw.scopes {
        let Some(scope) = api::scope(name) else {
            let known: Vec<_> = SCOPES.iter().map(|(n, _)| *n).collect();
            return Err(format!(
                "unknown scope {name:?}; api {API} has {}",
                known.join(", ")
            ));
        };
        scopes = scopes | scope;
    }
    let commands: Vec<Command> = (raw.commands.into_iter())
        .map(|c| Command {
            name: c.name,
            args: c.args,
            about: c.about,
        })
        .collect();
    check_commands(&raw.about, &commands).map_err(|fault| fault.to_string())?;
    Ok(Manifest {
        name: raw.name,
        version: raw.version,
        run: raw.run,
        scopes,
        about: raw.about,
        commands,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_manifest_reads() {
        let m = parse(
            r#"{"api":1,"name":"骰子","version":"0.1.0","run":["python3","dice.py"],
                "scopes":["presence","chat.mentions","chat.write"],"gates":[],"later":1}"#,
        )
        .unwrap();
        assert_eq!(
            m,
            Manifest {
                name: "骰子".into(),
                version: "0.1.0".into(),
                run: vec!["python3".into(), "dice.py".into()],
                scopes: Scopes::PRESENCE | Scopes::CHAT_MENTIONS | Scopes::CHAT_WRITE,
                about: String::new(),
                commands: Vec::new(),
            }
        );
    }

    #[test]
    fn a_manifest_reads_its_about_and_commands() {
        let m = parse(
            r#"{"api":1,"name":"骰子","version":"0.2.0","run":["python3","dice.py"],
                "about":"掷骰子，结果发在频道里",
                "commands":[{"name":"roll","args":"[NdM]","about":"掷骰子，默认 1d6"},
                            {"name":"flip"}],
                "scopes":["chat.commands","chat.write"],"gates":[]}"#,
        )
        .unwrap();
        assert_eq!(m.about, "掷骰子，结果发在频道里");
        let command = |name: &str, args: &str, about: &str| Command {
            name: name.into(),
            args: args.into(),
            about: about.into(),
        };
        assert_eq!(
            m.commands,
            [
                command("roll", "[NdM]", "掷骰子，默认 1d6"),
                command("flip", "", "")
            ]
        );
        assert_eq!(m.scopes, Scopes::CHAT_COMMANDS | Scopes::CHAT_WRITE);
    }

    /// A breach of the bounds refuses the start, and names the field.
    #[test]
    fn commands_past_their_bounds_are_refused_by_field() {
        let refused = |about: &str, commands: &str| {
            let text = format!(
                r#"{{"api":1,"name":"b","version":"1","run":["x"],"about":{about:?},"commands":[{commands}]}}"#
            );
            parse(&text).unwrap_err()
        };
        assert!(refused(&"a".repeat(61), "").starts_with("about:"));
        assert!(refused("a\nb", "").starts_with("about:"));
        let roll = r#"{"name":"roll"}"#;
        assert!(refused("", r#"{"name":"Roll"}"#).starts_with("commands[0].name:"));
        let long = format!(r#"{roll},{{"name":"x","args":"{}"}}"#, "a".repeat(33));
        assert!(refused("", &long).starts_with("commands[1].args:"));
        let about = format!(r#"{{"name":"x","about":"{}"}}"#, "a".repeat(31));
        assert!(refused("", &about).starts_with("commands[0].about:"));
        assert!(refused("", &format!("{roll},{roll}")).starts_with("commands[1].name:"));
        let many: Vec<_> = (0..17).map(|i| format!(r#"{{"name":"c{i}"}}"#)).collect();
        assert!(refused("", &many.join(",")).starts_with("commands:"));
    }

    #[test]
    fn what_this_runner_cannot_run_is_refused_by_name() {
        let refused = |text: &str| parse(text).unwrap_err();
        let base = |api: u32, scopes: &str, gates: &str| {
            format!(
                r#"{{"api":{api},"name":"b","version":"1","run":["x"],"scopes":[{scopes}],"gates":[{gates}]}}"#
            )
        };
        assert!(refused(&base(2, "", "")).contains("supports api 1"));
        assert!(refused(&base(1, "", r#""say""#)).contains("gates are not supported"));
        assert!(refused(&base(1, r#""voice.speak""#, "")).contains("chat.write"));
        assert!(refused(r#"{"api":1,"name":"","version":"1","run":["x"]}"#).contains("name"));
        assert!(refused(r#"{"api":1,"name":"b","version":"1","run":[]}"#).contains("run"));
        assert!(refused(r#"{"api":1,"name":"b","run":["x"]}"#).contains("version"));
    }
}
