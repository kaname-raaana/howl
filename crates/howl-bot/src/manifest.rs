//! `plugin.json`: what the plugin is, how to start it, and what it asks
//! the server for.

use std::fs;
use std::path::Path;

use howl_proto::{Scopes, valid_name};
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
    Ok(Manifest {
        name: raw.name,
        version: raw.version,
        run: raw.run,
        scopes,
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
            }
        );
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
