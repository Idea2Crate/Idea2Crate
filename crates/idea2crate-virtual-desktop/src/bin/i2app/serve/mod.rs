//! Host a desktop session over HTTP.
mod desktop;
mod http;
mod transport;

use crate::{Result, cli::RunOptions, mounts, package};

pub(super) fn run(options: RunOptions) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run_apps(options))
}

async fn run_apps(options: RunOptions) -> Result<()> {
    let transport = transport::Transport::from_options(&options)?;
    let single = options.apps.len() == 1;
    if !single
        && options
            .apps
            .iter()
            .any(|path| path.extension().is_none_or(|ext| ext != package::EXTENSION))
    {
        return Err("multiple app inputs require .i2app packages".into());
    }
    if options.apps.is_empty() && !options.mounts.is_empty() {
        return Err("mounting files requires an explicit app input".into());
    }
    let files = mounts::collect(&options.mounts)?;
    if let Some(key) = &options.tls_key {
        let key = key.canonicalize()?;
        if files.values().any(|file| file.source() == key) {
            return Err("the TLS private key must be outside the mounted files".into());
        }
    }
    let mut packages = Vec::new();
    let mut development = Vec::new();
    for path in &options.apps {
        let open_error = |error| format!("could not open {}: {error}", path.display());
        let bundle = package::open(path, &options.bindings, true).map_err(open_error)?;
        if bundle.install.is_some() {
            packages.push(bundle);
            continue;
        }
        development.push(desktop::GuestApp::development(
            development.len(),
            path,
            bundle,
            files.clone(),
        ));
    }
    let default_port = if single && !development.is_empty() {
        0
    } else {
        8080
    };
    desktop::serve(
        packages,
        development,
        files,
        options.address(default_port),
        transport,
        options.no_system_clipboard,
    )
    .await
}
