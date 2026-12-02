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
        Application, Identity, ResearchPermissions, Run, Start, Submission, Submit,
    };
    use tournamentai_science_desktop_client::archive::{DatasetSubmission, StagePair};
    use tournamentai_science_desktop_client::Preset;

    const HELP: &str = "TournamentAI scientific CLI (Windows; JSON stdout, diagnostics stderr)
Usage: tournamentai-science-cli COMMAND [--instance NAME] [options]
Reads never launch a host. Default namespace: desktop-synthetic-v1.
  capabilities | status | inventory | seed
  launch [--host EXE] [--profile release|debug] [--resident true] (resident requires explicit workspace)
  owner-shutdown (refuses active/queued work; leaves recovered paused work intact)
  operational-status | runtime-sessions [--after ID] [--limit 1..25]
  owner-settings [--request JSON_FILE] (owner only; running runtime; omitted request reads)
    Update JSON: {expectedRevision, computationalWorkers, preferredAcquisitionBytes:null|positive_bytes}.
    Capacity drains live; acquisition size is advisory aggregate body bytes, never an approval gate.
  implementations [--after ID] [--limit 1..25] | implementation --id ID
  implementation-preserve (owner, idle; also automatic before scientific execution)
  implementation-export --id ID --request-id ID --destination NEW_DIRECTORY
  start --request JSON_FILE [--host EXE] [--profile release|debug]
  monitor [--offset N]
  monitor-control --request JSON_FILE
  cache-list [--cache-dir DIR]
  cache-verify --snapshot ID [--cache-dir DIR]
  cache-export --snapshot ID --destination NEW_DIR [--cache-dir DIR]
  league --request JSON_FILE [--cache-dir DIR] [--host EXE]
  submit --request JSON_FILE [--cache-dir DIR] [--host EXE]
  submit-preset --request JSON_FILE [--preset frozen-one|frozen-three|frozen-diverse|endurance|large-racket] [--host EXE]
  result | setup | cancel | release | stop | single-result --instance-id HOST_INSTANCE --job JOB
  cancel-batch --instance-id HOST_INSTANCE --batch BATCH
  shutdown --instance-id HOST_INSTANCE --job CURRENT_SINGLE_JOB [--discard-completed true]
release also requires --confirm true; it unloads active memory, preserving the durable archive.
  import --pair DIR --request-id ID [--host EXE] [--profile release|debug]
  submit-dataset --request JSON_FILE [--host EXE] [--profile release|debug]
  archive-status | history [--after N] [--through N] [--limit 1..100]
  archived-attempt | archived-result --attempt ID
  champion --champion ID | operation --operation KEY
  retry | start-paused --attempt ID --request-id ID
  cancel-paused --attempt ID (stops recovered unstarted work without computation)
  archive-limit --bytes N (0 removes the configured artifact quota)
  archive-verify (idle runtime; integrity checks, not scientific replay)
  archive-backup --request-id ID --destination NEW_DIRECTORY
  archive-restore --request-id ID --source BACKUP_DIRECTORY --destination NEW_DIRECTORY
All commands accept --workspace ABSOLUTE_DIRECTORY. Workspace writes belong to the runtime.
  authority --request OWNER_POLICY_JSON (idle runtime; finite owner grant, no MCP equivalent)
  evaluation-owner --action policy|status --request JSON_FILE (owner only)
  acquisition-owner --action grant|status --request JSON_FILE (owner only; status takes {})
  acquisition-credential --action set|remove --binding ID (owner only; set reads one secret line from stdin, never an argument/file)
  preparation-owner --action policy|ingest|status --request JSON_FILE (owner only; status takes {})
  research --tool NAME --request ARGUMENTS_JSON [--operate true] [--artifacts true] [--practice-data true] [--evaluation-results true] [--remote-acquisition true] (attachment only)
  migrate-workspace --workspace ABSOLUTE_DIRECTORY [--host EXE] (runtime must be stopped)
Run launch/start/submit from an independent user process for the verified ownership conditions.
Detached launch does not escape an enclosing kill-on-close Windows Job Object.";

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
    fn identity(args: &BTreeMap<String, String>) -> Result<Identity, String> {
        Ok(Identity {
            instance: required(args, "instance-id")?.into(),
            job: required(args, "job")?.into(),
        })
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
    fn stage_file(path: &Path, cap: u64) -> Result<Vec<u8>, String> {
        if std::fs::metadata(path)
            .map_err(|_| "Prepared stage file unavailable.")?
            .len()
            > cap
        {
            return Err("Prepared stage file exceeds its limit.".into());
        }
        std::fs::read(path).map_err(|_| "Prepared stage file unavailable.".into())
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
        let allowed: &[&str] = match command.as_str() {
            "owner-shutdown" | "operational-status" | "implementation-preserve" => &[],
            "runtime-sessions" | "implementations" => &["after", "limit"],
            "implementation" => &["id"],
            "implementation-export" => &["id", "request-id", "destination"],
            "authority" | "owner-settings" => &["request"],
            "monitor" => &["offset"],
            "monitor-control" => &["request"],
            "cache-list" => &["cache-dir"],
            "cache-verify" | "cache-export" => &["cache-dir", "snapshot", "destination"],
            "preparation-owner" | "evaluation-owner" | "acquisition-owner" => {
                &["action", "request"]
            }
            "acquisition-credential" => &["action", "binding"],
            "research" => &[
                "tool",
                "request",
                "operate",
                "artifacts",
                "practice-data",
                "evaluation-results",
                "remote-acquisition",
            ],
            "migrate-workspace" => &["host", "profile"],
            "capabilities" | "status" | "inventory" | "seed" => &[],
            "launch" => &["host", "profile", "resident"],
            "start" => &["request", "host", "profile"],
            "league" | "submit" => &["request", "cache-dir", "host", "profile"],
            "submit-preset" => &["request", "preset", "host", "profile"],
            "import" => &["pair", "request-id", "host", "profile"],
            "submit-dataset" => &["request", "host", "profile"],
            "archive-status" | "archive-verify" => &[],
            "history" => &["after", "through", "limit"],
            "archived-attempt" | "archived-result" | "cancel-paused" => &["attempt"],
            "champion" => &["champion"],
            "operation" => &["operation"],
            "retry" | "start-paused" => &["attempt", "request-id"],
            "archive-limit" => &["bytes"],
            "archive-backup" => &["request-id", "destination"],
            "archive-restore" => &["request-id", "source", "destination"],
            "result" | "setup" | "cancel" | "stop" | "single-result" => &["instance-id", "job"],
            "release" => &["instance-id", "job", "confirm"],
            "cancel-batch" => &["instance-id", "batch"],
            "shutdown" => &["instance-id", "job", "discard-completed"],
            _ => return Err("Unknown command. Use --help.".into()),
        };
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
            "authority" => {
                json!({"authority":app.owner_authority(read_json::<tournamentai_science_host::research::Authority>(request()?)?).await?})
            }
            "acquisition-credential" => {
                let action = required(&args, "action")?;
                let binding = required(&args, "binding")?;
                let value = match action {
                    "set" => {
                        use std::io::{IsTerminal, Read};
                        if std::io::stdin().is_terminal() {
                            return Err("Supply the secret through a private stdin pipe; interactive echo is refused.".into());
                        }
                        let mut bytes = Vec::new();
                        std::io::stdin()
                            .take(2403)
                            .read_to_end(&mut bytes)
                            .map_err(|_| "Credential input unavailable")?;
                        if bytes.len() > 2402 {
                            bytes.fill(0);
                            return Err("Credential input exceeds limit".into());
                        }
                        let text = std::str::from_utf8(&bytes)
                            .ok()
                            .map(|s| s.trim_end_matches(['\r', '\n']).to_string());
                        bytes.fill(0);
                        let secret = text.ok_or("Credential input must be UTF-8")?;
                        if secret.is_empty()
                            || secret.len() > 2400
                            || !secret.bytes().all(|b| (33..=126).contains(&b))
                        {
                            return Err("Invalid credential input".into());
                        }
                        json!({"bindingId":binding,"secret":secret})
                    }
                    "remove" => json!({"bindingId":binding}),
                    _ => return Err("Invalid credential action".into()),
                };
                app.preparation_owner(format!("acquisition_credential_{action}"), value)
                    .await?
            }
            "acquisition-owner" | "evaluation-owner" => {
                let action = required(&args, "action")?;
                let acquisition = command == "acquisition-owner";
                if !(if acquisition {
                    &["grant", "status"]
                } else {
                    &["policy", "status"]
                })
                .contains(&action)
                {
                    return Err("Invalid owner action".into());
                }
                app.preparation_owner(
                    format!(
                        "{}_{action}",
                        if acquisition {
                            "acquisition"
                        } else {
                            "evaluation"
                        }
                    ),
                    read_json::<Value>(request()?)?,
                )
                .await?
            }
            "preparation-owner" => {
                app.preparation_owner(
                    required(&args, "action")?.into(),
                    read_json::<Value>(request()?)?,
                )
                .await?
            }
            "research" => {
                let flag = |key: &str| -> Result<bool, String> {
                    match args.get(key).map(String::as_str) {
                        None | Some("false") => Ok(false),
                        Some("true") => Ok(true),
                        _ => Err(format!("Invalid --{key}.")),
                    }
                };
                app.research_with_permissions(
                    ResearchPermissions {
                        operate: flag("operate")?,
                        artifacts: flag("artifacts")?,
                        practice: flag("practice-data")?,
                        evaluation_results: flag("evaluation-results")?,
                        remote_acquisition: flag("remote-acquisition")?,
                    },
                    required(&args, "tool")?,
                    read_json::<Value>(request()?)?,
                )
                .await?
            }
            "migrate-workspace" => {
                runtime::migrate_workspace(&host()?, Path::new(required(&args, "workspace")?))?
            }
            "seed" => json!({"seed":Application::seed()?}),
            "status" => json!({"status":app.status().await?}),
            "capabilities" => json!({"capabilities":app.capabilities().await?}),
            "inventory" => json!({"inventory":app.experiments().await?}),
            "launch" => {
                let resident = match args.get("resident").map(String::as_str) {
                    None | Some("false") => false,
                    Some("true") => true,
                    _ => return Err("--resident requires true or false.".into()),
                };
                if resident {
                    json!({"status":app.launch_resident(&host()?,mode.name()).await?})
                } else {
                    json!({"status":app.launch(&host()?,mode.name()).await?})
                }
            }
            "import" => {
                let pair = Path::new(required(&args, "pair")?);
                json!({"import":app.import_stages(&host()?,mode.name(),required(&args,"request-id")?.into(),StagePair{
                    manifest:stage_file(&pair.join("manifest.json"),2*1024*1024)?,practice:stage_file(&pair.join("practice.json"),16*1024*1024)?,championship:stage_file(&pair.join("championship.json"),16*1024*1024)?,
                }).await?})
            }
            "submit-dataset" => {
                json!({"submission":app.submit_dataset(&host()?,mode.name(),read_json::<DatasetSubmission>(request()?)?).await?})
            }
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
            "archive-limit" => {
                json!({"limit":app.archive_limit(required(&args,"bytes")?.parse::<u64>().map_err(|_|"Invalid storage limit.")?).await?})
            }
            "archive-verify" => json!({"verification":app.archive_verify().await?}),
            "archive-backup" => {
                json!({"backup":app.archive_backup(required(&args,"request-id")?.into(),required(&args,"destination")?.into()).await?})
            }
            "archive-restore" => {
                json!({"restore":app.archive_restore(required(&args,"request-id")?.into(),required(&args,"source")?.into(),required(&args,"destination")?.into()).await?})
            }
            "start" => {
                json!({"status":app.start_profile(&host()?,read_json::<Start>(request()?)?,mode.name()).await?})
            }
            "league" => {
                json!({"status":app.start_league(cache(&args)?,&host()?,mode.name(),read_json::<Run>(request()?)?).await?})
            }
            "submit" => {
                json!({"batch":app.submit(cache(&args)?,&host()?,mode.name(),read_json::<Submit>(request()?)?).await?})
            }
            "submit-preset" => {
                let preset: Preset = serde_json::from_value(json!(args
                    .get("preset")
                    .map_or("frozen-one", String::as_str)))
                .map_err(|_| "Invalid preset.")?;
                json!({"batch":app.submit_experiment(&host()?,mode.name(),read_json::<Submission>(request()?)?,
                    tournamentai_science_host::package::encode(preset.input())).await?})
            }
            "result" => json!({"result":app.experiment_result(identity(&args)?).await?}),
            "single-result" => json!({"result":app.result(identity(&args)?).await?}),
            "stop" => json!({"status":app.stop(identity(&args)?).await?}),
            "setup" => json!({"setup":app.experiment_setup(identity(&args)?).await?}),
            "cancel" | "release" => {
                let id = identity(&args)?;
                let release = command == "release";
                if release && args.get("confirm").map(String::as_str) != Some("true") {
                    return Err(
                        "Release requires --confirm true; the active result will be unloaded."
                            .into(),
                    );
                }
                app.experiment_action(id.instance, Some(id.job), None, release)
                    .await?;
                json!({"ok":true})
            }
            "cancel-batch" => {
                app.experiment_action(
                    required(&args, "instance-id")?.into(),
                    None,
                    Some(required(&args, "batch")?.into()),
                    false,
                )
                .await?;
                json!({"ok":true})
            }
            "shutdown" => {
                let discard = match args.get("discard-completed").map(String::as_str) {
                    Some("true") => true,
                    None | Some("false") => false,
                    _ => return Err("Invalid discard confirmation.".into()),
                };
                app.restart_idle(identity(&args)?, discard).await?;
                json!({"ok":true})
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
