#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#[cfg(windows)]
fn main() -> std::io::Result<()> {
    let result = run();
    if let Err(error) = &result {
        tournamentai_science_host::startup::failure(error);
    }
    result
}
#[cfg(windows)]
fn run() -> std::io::Result<()> {
    use tournamentai_science_host::{transport, windows::Endpoint};
    let args: Vec<_> = std::env::args().collect();
    if args.len() == 2 && args[1] == "--acquisition-worker" {
        return tournamentai_acquisition_v1::worker::child_main();
    }
    if args.len() == 2 && args[1] == "--exhibition-worker" {
        return tournamentai_science_host::exhibition::worker::child_main();
    }
    if args.len() == 4 && args[1] == "--migrate-workspace" && args[2] == "--workspace" {
        let result = tournamentai_science_host::archive::Archive::migrate(
            std::path::PathBuf::from(&args[3]),
        )
        .map_err(std::io::Error::other)?;
        println!("{result}");
        return Ok(());
    }
    if args.len() == 4 && args[1] == "--client-start" {
        // Developer lifecycle probe: only an isolated per-user endpoint is accepted.
        let id = args[2]
            .rsplit(".Test.")
            .next()
            .ok_or_else(|| std::io::Error::other("instance"))?;
        let ep = Endpoint::test_instance(id)?;
        if ep.pipe_name() != args[2] {
            return Err(std::io::Error::other("endpoint"));
        }
        let response = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(transport::request(
                &ep,
                &tournamentai_science_host::protocol::Request::Start {
                    job: args[3].clone(),
                },
            ))?;
        if response["ok"] != true {
            return Err(std::io::Error::other("start_rejected"));
        }
        return Ok(());
    }
    // Prototype endpoints always require an explicit isolated instance.
    if args.len() < 4 || args[1] != "--serve" || args[2] != "--test-instance" {
        return Err(std::io::Error::other(
            "Expected --serve --test-instance <id>",
        ));
    }
    let mut workspace = None;
    let mut fault = None;
    let mut resident = None;
    let mut index = 4;
    while index < args.len() {
        if index + 1 >= args.len() {
            return Err(std::io::Error::other("Missing runtime option value"));
        }
        match args[index].as_str() {
            "--resident" if resident.is_none() => {
                resident = Some(match args[index + 1].as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err(std::io::Error::other("--resident requires true or false")),
                });
            }
            "--workspace" if workspace.is_none() => {
                workspace = Some(std::path::PathBuf::from(&args[index + 1]))
            }
            "--durability-fault"
                if cfg!(feature = "durability-test")
                    && args[3].starts_with("desktop-test-phase3-")
                    && fault.is_none() =>
            {
                fault = Some(args[index + 1].clone())
            }
            _ => return Err(std::io::Error::other("Unsupported runtime option")),
        }
        index += 2;
    }
    let ep = Endpoint::test_instance(&args[3])?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(transport::serve_workspace_resident(
            ep,
            workspace,
            fault,
            resident.unwrap_or(false),
        ))
}
#[cfg(not(windows))]
fn main() {
    panic!("Windows scientific host");
}
