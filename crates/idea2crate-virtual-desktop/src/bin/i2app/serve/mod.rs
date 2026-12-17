//! Host a desktop session over HTTP.
mod http;
mod transport;

use crate::{Result, cli::RunOptions, mounts, site::desktop};

pub(super) fn run(options: RunOptions) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run_apps(options))
}

async fn run_apps(options: RunOptions) -> Result<()> {
    let transport = transport::Transport::from_options(&options)?;
    if options.input.apps.is_empty() && !options.mounts.is_empty() {
        return Err("mounting files requires an explicit app input".into());
    }
    let files = mounts::collect(&options.mounts)?;
    if let Some(key) = &options.tls_key {
        let key = key.canonicalize()?;
        if files.values().any(|file| file.source() == key) {
            return Err("the TLS private key must be outside the mounted files".into());
        }
    }
    let desktop = desktop::build(&options.input, &files, None)?;
    http::serve(
        desktop.assets,
        desktop.files,
        options.address(desktop.default_port),
        transport,
    )
    .await
}
