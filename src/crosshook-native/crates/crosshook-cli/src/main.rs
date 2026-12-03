mod args;
mod cli_error;
mod diagnostics;
mod flatpak_data;
mod launch;
mod profile;
mod session_presenter;
mod status;
mod steam;
mod store;

use args::{Cli, Command};
use clap::{CommandFactory, Parser};
use cli_error::CliError;

fn main() {
    // Parsing exits for --help, --version and usage errors, so those never
    // touch CrossHook data.
    let cli = Cli::parse();
    // Before the Tokio runtime exists: the XDG override mutates the process
    // environment, which is only sound while this is the only thread.
    if cli.command.uses_data() {
        flatpak_data::apply_flatpak_data_mode();
    }

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("failed to start the async runtime: {error}");
            std::process::exit(1);
        }
    };
    if let Err(error) = runtime.block_on(run(cli)) {
        eprintln!("{error}");
        std::process::exit(error.exit_code());
    }
}

async fn run(cli: Cli) -> Result<(), CliError> {
    match cli.command {
        Command::Launch(command) => launch::launch_profile(command, &cli.global).await?,
        Command::Profile(command) => profile::handle_profile_command(command, &cli.global).await?,
        Command::Steam(command) => steam::handle_steam_command(command, &cli.global).await?,
        Command::Diagnostics(args) => diagnostics::handle_diagnostics_command(args, &cli.global)?,
        Command::Status => status::handle_status_command(&cli.global).await?,
        Command::Completions { shell } => {
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, "crosshook", &mut std::io::stdout());
        }
    }

    Ok(())
}
