#[cfg(windows)]
mod cli {
    use serde::de::DeserializeOwned;
    use serde_json::{json, Value};
    use std::{
        collections::BTreeMap,
        path::{Path, PathBuf},
        sync::Arc,
    };
    use tournamentai_application_api::cached_input::Store;
    use tournamentai_application_api::{
        runtime::{self, Mode},
        Application,
    };

    const HELP:&str="TournamentAI scientific interface v2. Use research --tool NAME --request JSON. Public complete-file acquisition only; no dataset imports, credentials, grants or scientific permission flags. Owner controls and archive verification/backup/restore remain available.";

    fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, String> {
        if std::fs::metadata(path)
            .map_err(|_| "Request file unavailable.")?
            .len()
            > 64 * 1024
        {
            return Err("Request file exceeds 64 KiB.".into());
        }
        serde_json::from_slice(&std::fs::read(path).map_err(|_| "Request file unavailable.")?)
            .map_err(|_| "Invalid request JSON or unknown fields.".into())
    }
    fn required<'a>(args: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str, String> {
        args.get(key)
            .map(String::as_str)
            .ok_or_else(|| format!("Missing --{key}."))
    }

    fn cache(args: &BTreeMap<String, String>) -> Result<Arc<Store>, String> {
        let path = match args.get("cache-dir") {
            Some(path) => PathBuf::from(path),
            None => PathBuf::from(
                std::env::var_os("LOCALAPPDATA").ok_or("Local application data unavailable.")?,
            )
            .join("com.tournamentai.desktop/ballhopper-snapshots-v1"),
        };
        Store::new(path).map(Arc::new).map_err(|e| e.to_string())
    }

    pub async fn run() -> Result<Option<Value>, String> {
        let mut tokens = std::env::args().skip(1);
        let command = tokens.next().unwrap_or_else(|| "help".into());
        if command == "help" || command == "--help" {
            println!("{HELP}");
            return Ok(None);
        }
        let mut args = BTreeMap::new();
        while let Some(key) = tokens.next() {
            let key = key
                .strip_prefix("--")
                .ok_or("Options require --name value.")?
                .to_string();
            let value = tokens.next().ok_or("Option value missing.")?;
            if args.insert(key, value).is_some() {
                return Err("Duplicate option.".into());
            }
        }
        let supported = [
            "owner-shutdown",
            "operational-status",
            "implementation-preserve",
            "runtime-sessions",
            "implementations",
            "implementation",
            "implementation-export",
            "owner-settings",
            "monitor",
            "monitor-control",
            "research",
            "capabilities",
            "status",
            "seed",
            "launch",
            "archive-status",
            "history",
            "archived-attempt",
            "archived-result",
            "champion",
            "operation",
            "retry",
            "start-paused",
            "cancel-paused",
            "archive-verify",
            "archive-backup",
            "archive-restore",
            "cache-list",
            "cache-verify",
            "cache-export",
        ];
        if !supported.contains(&command.as_str()) {
            return Err("Retired or unknown command".into());
        }
        let allowed: &[&str] = &[
            "host",
            "profile",
            "resident",
            "tool",
            "request",
            "id",
            "request-id",
            "destination",
            "source",
            "after",
            "through",
            "limit",
            "attempt",
            "champion",
            "operation",
            "offset",
            "cache-dir",
            "snapshot",
        ];
        if args
            .keys()
            .any(|key| key != "instance" && key != "workspace" && !allowed.contains(&key.as_str()))
        {
            return Err("Unknown option for this command.".into());
        }
        let namespace = args
            .get("instance")
            .map_or("desktop-synthetic-v1", String::as_str);
        let app = match args.get("workspace") {
            Some(path) => Application::with_workspace(namespace, PathBuf::from(path))?,
            None => Application::new(namespace)?,
        };
        let mode = match args.get("profile").map(String::as_str).unwrap_or("release") {
            "release" => Mode::Release,
            "debug" => Mode::Debug,
            _ => return Err("Invalid profile.".into()),
        };
        let host = || {
            args.get("host")
                .map(PathBuf::from)
                .map(Ok)
                .unwrap_or_else(|| runtime::resolve(mode))
        };
        let request = || required(&args, "request").map(Path::new);
        let value = match command.as_str() {
            "monitor" => {
                json!({"observation":app.monitor_observe(args.get("offset").map_or(Ok(0),|v|v.parse::<usize>().map_err(|_|"Invalid offset"))?).await?})
            }
            "monitor-control" => {
                json!({"result":app.monitor_control(read_json::<tournamentai_science_desktop_client::monitor::Control>(request()?)?).await?})
            }
            "cache-list" => json!({"snapshots":cache(&args)?.list().map_err(|e|e.to_string())?}),
            "cache-verify" => {
                json!({"snapshot":cache(&args)?.verify(required(&args,"snapshot")?).map_err(|e|e.to_string())?})
            }
            "cache-export" => {
                let c = cache(&args)?;
                c.export(
                    required(&args, "snapshot")?,
                    Path::new(required(&args, "destination")?),
                )
                .map_err(|e| e.to_string())?;
                json!({"exported":true})
            }
            "owner-settings" => json!({"ownerSettings":match args.get("request") {
                Some(file)=>app.owner_settings_update(read_json::<tournamentai_science_host::owner_settings::Update>(Path::new(file))?).await?,
                None=>app.owner_settings().await?,
            }}),
            "launch" => serde_json::to_value(
                app.launch_resident(
                    &host()?,
                    args.get("profile").map(String::as_str).unwrap_or("release"),
                )
                .await?,
            )
            .map_err(|e| e.to_string())?,
            "owner-shutdown" => json!({"shutdown":app.owner_shutdown_runtime().await?}),
            "operational-status" => app.operational_status().await?,
            "runtime-sessions" | "implementations" => {
                let after = args.get("after").cloned().unwrap_or_default();
                let limit = args
                    .get("limit")
                    .map(|v| v.parse::<usize>())
                    .transpose()
                    .map_err(|_| "Invalid page limit.")?
                    .unwrap_or(10);
                if command == "runtime-sessions" {
                    json!({"sessions":app.runtime_sessions(after,limit).await?})
                } else {
                    json!({"implementations":app.implementation_list(after,limit).await?})
                }
            }
            "implementation" => {
                json!({"implementation":app.implementation_get(required(&args,"id")?.into()).await?})
            }
            "implementation-preserve" => {
                json!({"implementation":app.implementation_preserve().await?})
            }
            "implementation-export" => {
                json!({"export":app.implementation_export(required(&args,"request-id")?.into(),required(&args,"id")?.into(),required(&args,"destination")?.into()).await?})
            }

            "research" => {
                app.research(required(&args, "tool")?, read_json::<Value>(request()?)?)
                    .await?
            }

            "seed" => json!({"seed":Application::seed()?}),
            "status" => json!({"status":app.status().await?}),
            "capabilities" => json!({"capabilities":app.capabilities().await?}),

            "archive-status" => json!({"workspace":app.archive_status().await?}),
            "history" => {
                let after = args
                    .get("after")
                    .map(|v| v.parse::<u64>())
                    .transpose()
                    .map_err(|_| "Invalid history cursor.")?
                    .unwrap_or(0);
                let through = args
                    .get("through")
                    .map(|v| v.parse::<u64>())
                    .transpose()
                    .map_err(|_| "Invalid history cursor.")?;
                let limit = args
                    .get("limit")
                    .map(|v| v.parse::<usize>())
                    .transpose()
                    .map_err(|_| "Invalid page limit.")?
                    .unwrap_or(50);
                json!({"history":app.archive_list(after,through,limit).await?})
            }
            "archived-attempt" => {
                json!({"attempt":app.archive_attempt(required(&args,"attempt")?.into()).await?})
            }
            "archived-result" => {
                json!({"result":app.archive_result(required(&args,"attempt")?.into()).await?})
            }
            "cancel-paused" => {
                json!({"execution":app.archive_cancel_paused(required(&args,"attempt")?.into()).await?})
            }
            "champion" => {
                json!({"champion":app.archive_champion(required(&args,"champion")?.into()).await?})
            }
            "operation" => {
                json!({"operation":app.archive_operation(required(&args,"operation")?.into()).await?})
            }
            "retry" | "start-paused" => {
                json!({"execution":app.archive_run(required(&args,"request-id")?.into(),required(&args,"attempt")?.into(),command=="retry").await?})
            }

            "archive-verify" => json!({"verification":app.archive_verify().await?}),
            "archive-backup" => {
                json!({"backup":app.archive_backup(required(&args,"request-id")?.into(),required(&args,"destination")?.into()).await?})
            }
            "archive-restore" => {
                json!({"restore":app.archive_restore(required(&args,"request-id")?.into(),required(&args,"source")?.into(),required(&args,"destination")?.into()).await?})
            }

            _ => unreachable!(),
        };
        Ok(Some(value))
    }
}

#[cfg(windows)]
fn main() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("CLI runtime");
    match runtime.block_on(cli::run()) {
        Ok(Some(value)) => {
            println!("{value}");
            if value
                .get("verification")
                .is_some_and(|v| v["complete"] != true)
            {
                eprintln!("Archive integrity errors reported.");
                std::process::exit(2);
            }
        }
        Ok(None) => {}
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("The scientific CLI currently supports Windows only.");
    std::process::exit(1);
}
