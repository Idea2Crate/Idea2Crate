mod asset;
mod cargo_config;
mod cli;
mod desktop;
mod embedded;
mod mounts;
mod package;
mod serve;
mod site;
mod sysroot;

use clap::Parser;
use cli::{Cli, Command, SysrootCommand};
use std::error::Error;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn main() {
    match cargo_config::run_linker().unwrap_or_else(|| run().map(|()| 0)) {
        Ok(0) => {}
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("{}: {error}", env!("CARGO_BIN_NAME"));
            std::process::exit(1);
        }
    }
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Run(options) => serve::run(options),
        Command::Pack(options) => package::pack(options),
        Command::ExportSite(options) => site::export(options),
        Command::CargoConfig(options) => cargo_config::print_path(options),
        Command::Sysroot(SysrootCommand::List { json }) => sysroot::list(json),
    }
}
