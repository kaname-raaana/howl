use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use howl_bot::runner::{self, Options};
use howl_proto::{Invite, cli};

const STATE: &str = ".howl-bot";

const HELP: &str = "\
Runs a plugin as an extension of a Howl server

Usage: howl-bot run <PLUGIN> [OPTIONS]
       howl-bot dev <PLUGIN> [--trace]

Commands:
  run  Connects the plugin to its server, and keeps it connected
  dev  Runs the plugin on a server of its own, with its scopes granted; each line typed is a member's chat message

Arguments:
  <PLUGIN>  The directory with plugin.json

Options:
      --link <LINK>    The extension link an admin made, to register with. A later run needs none
      --state <STATE>  The extension's key and server; keep it private [default: <PLUGIN>/.howl-bot]
      --trace          Logs every line to and from the plugin
  -h, --help           Print help
";

#[derive(Debug, PartialEq)]
enum Command {
    Run(Options),
    Dev { plugin: PathBuf, trace: bool },
    Help,
}

fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command, cli::Error> {
    use cli::Arg::*;
    let mut args = cli::Args::new(args, &[]);
    let mut command = None;
    let mut plugin: Option<PathBuf> = None;
    let mut link = None;
    let mut state: Option<PathBuf> = None;
    let mut trace = false;
    while let Some(arg) = args.next_arg()? {
        match arg {
            Short('h') | Long("help") => return Ok(Command::Help),
            Value(v) if command.is_none() && (v == "run" || v == "dev") => command = Some(v),
            Value(v) if command.is_some() && plugin.is_none() => plugin = Some(v.into()),
            Long("link") => {
                link = Some(args.read(|l| Invite::parse(l).ok_or("not a howl:// link"))?);
            }
            Long("state") => state = Some(args.value()?.into()),
            Long("trace") => trace = true,
            _ => return Err(arg.unexpected()),
        }
    }
    let Some(command) = command else {
        return Ok(Command::Help);
    };
    let plugin = plugin.ok_or("missing <PLUGIN>, the directory with plugin.json")?;
    if command == "dev" {
        if link.is_some() || state.is_some() {
            return Err("dev takes no --link or --state".into());
        }
        return Ok(Command::Dev { plugin, trace });
    }
    let state = state.unwrap_or_else(|| plugin.join(STATE));
    Ok(Command::Run(Options {
        plugin,
        state,
        link,
        trace,
    }))
}

#[tokio::main]
async fn main() -> ExitCode {
    let command = match parse(std::env::args_os()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("howl-bot: {e}\n\n{HELP}");
            return ExitCode::from(2);
        }
    };
    let ran = match command {
        Command::Help => {
            print!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Command::Run(o) => tokio::select! {
            ran = runner::run(o) => ran.map(|never| match never {}),
            _ = tokio::signal::ctrl_c() => Ok(()),
        },
        Command::Dev { plugin, trace } => tokio::select! {
            ran = howl_bot::dev::dev(plugin, trace, tokio::io::stdin(), tokio::io::stdout()) => ran,
            _ = tokio::signal::ctrl_c() => Ok(()),
        },
    };
    match ran {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("howl-bot: {why}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(args: &[&str]) -> Result<Command, String> {
        let args = std::iter::once("howl-bot").chain(args.iter().copied());
        parse(args.map(OsString::from)).map_err(|e| e.to_string())
    }

    #[test]
    fn the_command_line_reads() {
        let link = "howl://127.0.0.1:7900/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA?i=AAAAAAAAAAAAAAAAAAAAAA";
        assert_eq!(
            parse_str(&["run", "dice", "--link", link, "--trace"]).unwrap(),
            Command::Run(Options {
                plugin: "dice".into(),
                state: PathBuf::from("dice").join(STATE),
                link: Invite::parse(link),
                trace: true,
            })
        );
        assert_eq!(
            parse_str(&["run", "dice", "--state", "s"]).unwrap(),
            Command::Run(Options {
                plugin: "dice".into(),
                state: "s".into(),
                link: None,
                trace: false,
            })
        );
        assert_eq!(
            parse_str(&["dev", "dice"]).unwrap(),
            Command::Dev {
                plugin: "dice".into(),
                trace: false
            }
        );
        assert_eq!(parse_str(&[]).unwrap(), Command::Help);
        assert!(parse_str(&["run"]).unwrap_err().contains("PLUGIN"));
        assert!(
            parse_str(&["run", "dice", "--link", "x"])
                .unwrap_err()
                .contains("howl://")
        );
        assert!(parse_str(&["dev", "dice", "--state", "s"]).is_err());
        assert!(parse_str(&["run", "a", "b"]).is_err());
    }
}
