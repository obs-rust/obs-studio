//! CLI entry point shared by the Cargo binary and the CMake-packaged attach bridge (#7036).

use std::process::ExitCode;

use crate::{Client, DEFAULT_PORT, describe_stream_status, mcp};

const USAGE: &str = "\
Usage: obs-studio-rust [OPTIONS] <COMMAND>
       obs-studio-rust --mcp
       obs-studio-rust --mcp-attach [ENDPOINT]
       obs-studio-rust --mcp-listen [ENDPOINT]

Control OBS Studio streaming over obs-websocket v5, or connect MCP clients.

Commands:
  status    Show whether OBS is streaming
  start     Start streaming
  stop      Stop streaming
  toggle    Start streaming if stopped, stop it if live
  version   Show the OBS and obs-websocket versions

Options:
  --host <HOST>          obs-websocket host [default: localhost]
  --port <PORT>          obs-websocket port [default: 4455]
  --password <PASSWORD>  obs-websocket password [env: OBS_WEBSOCKET_PASSWORD]
  --json                Print response data as JSON
  --record-dir <DIR>     With --mcp/--mcp-listen: where record_start writes files
  --mcp                  Start libobs and serve MCP over stdin/stdout (needs a
                         build with --features bundled-native); logs go to stderr
  --mcp-attach [PATH]    Bridge stdin/stdout to a running OBS-Studio-Rust app's
                         owner-only local MCP socket/named pipe
  --mcp-listen [PATH]    Start headless libobs and listen on the owner-only
                         local MCP socket/named pipe (needs bundled-native)
  -h, --help             Print help
  -V, --version          Print version
";

struct Args {
    host: String,
    port: u16,
    password: Option<String>,
    json: bool,
    mcp: bool,
    mcp_attach: bool,
    mcp_listen: bool,
    record_dir: Option<String>,
    command: String,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut host = "localhost".to_owned();
    let mut port = DEFAULT_PORT;
    let mut password = std::env::var("OBS_WEBSOCKET_PASSWORD")
        .ok()
        .filter(|p| !p.is_empty());
    let mut command = None;
    let mut json = false;
    let mut mcp = false;
    let mut mcp_attach = false;
    let mut mcp_listen = false;
    let mut record_dir = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("obs-studio-rust {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--host" => host = value("--host")?,
            "--port" => {
                let raw = value("--port")?;
                port = raw.parse().map_err(|_| format!("invalid port: {raw}"))?;
            }
            "--password" => password = Some(value("--password")?),
            "--json" => json = true,
            "--mcp" => mcp = true,
            "--mcp-attach" => mcp_attach = true,
            "--mcp-listen" => mcp_listen = true,
            "--record-dir" => record_dir = Some(value("--record-dir")?),
            _ if arg.starts_with('-') => return Err(format!("unknown option: {arg}")),
            _ if command.is_none() => command = Some(arg),
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    let command = match command {
        Some(command) => command,
        None if mcp || mcp_attach || mcp_listen => String::new(),
        None => return Err("missing command".to_owned()),
    };
    if u8::from(mcp) + u8::from(mcp_attach) + u8::from(mcp_listen) > 1 {
        return Err("choose --mcp or --mcp-attach".to_owned());
    }
    if mcp && !command.is_empty() {
        return Err("--mcp takes no command".to_owned());
    }
    Ok(Some(Args {
        host,
        port,
        password,
        json,
        mcp,
        mcp_attach,
        mcp_listen,
        record_dir,
        command,
    }))
}

fn run(args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    let request = match args.command.as_str() {
        "status" => "GetStreamStatus",
        "start" => "StartStream",
        "stop" => "StopStream",
        "toggle" => "ToggleStream",
        "version" => "GetVersion",
        other => return Err(format!("unknown command: {other}").into()),
    };
    let mut client = Client::connect(&args.host, args.port, args.password.as_deref())?;
    let response = client.request(request, None)?;
    if args.json {
        println!("{response}");
    } else {
        match args.command.as_str() {
            "status" => println!("{}", describe_stream_status(&response)),
            "start" => println!("stream: starting"),
            "stop" => println!("stream: stopping"),
            "toggle" => match response.get("outputActive").and_then(|v| v.as_bool()) {
                Some(true) => println!("stream: starting"),
                _ => println!("stream: stopping"),
            },
            _ => println!(
                "OBS {} (obs-websocket {}, {})",
                response["obsVersion"].as_str().unwrap_or("?"),
                response["obsWebSocketVersion"].as_str().unwrap_or("?"),
                response["platformDescription"].as_str().unwrap_or("?"),
            ),
        }
    }
    client.close()?;
    Ok(())
}

/// Runs the CLI against `std::env::args()`, returning an integer process exit code.
#[must_use]
pub fn run_exit_code() -> i32 {
    let args = match parse_args() {
        Ok(Some(args)) => args,
        Ok(None) => return 0,
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            return 2;
        }
    };
    let result = if args.mcp_listen {
        mcp::listen(
            args.record_dir.as_deref(),
            (!args.command.is_empty()).then_some(args.command.as_str()),
        )
        .map_err(Box::from)
    } else if args.mcp_attach {
        obs_mcp::platform::proxy(&obs_mcp::platform::EndpointOptions {
            socket: (!args.command.is_empty()).then(|| args.command.clone().into()),
        })
        .map_err(Box::from)
    } else if args.mcp {
        mcp::run(args.record_dir.as_deref()).map_err(Box::from)
    } else {
        run(&args)
    };
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

/// Runs the CLI against `std::env::args()`.
pub fn run_from_env() -> ExitCode {
    match run_exit_code() {
        0 => ExitCode::SUCCESS,
        2 => ExitCode::from(2),
        _ => ExitCode::FAILURE,
    }
}
