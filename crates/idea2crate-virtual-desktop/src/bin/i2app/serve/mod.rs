//! Host a desktop session over HTTP.
mod http;
mod transport;

use crate::{Result, cli::RunOptions, desktop, embedded, mounts, package};

pub(super) fn run(options: RunOptions) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run_apps(options))
}

async fn run_apps(options: RunOptions) -> Result<()> {
    let transport = transport::Transport::from_options(&options)?;
    if options.input.is_empty() && !options.mounts.is_empty() {
        return Err("mounting files requires an explicit app input".into());
    }
    let files = mounts::collect(&options.mounts)?;
    if let Some(key) = &options.tls_key {
        let key = key.canonicalize()?;
        if files.values().any(|file| file.source() == key) {
            return Err("the TLS private key must be outside the mounted files".into());
        }
    }
    let mut live = mounts::Files::new();
    let desktop = desktop::build(
        &options.input,
        |path| package::open(path, &options.input.bindings, true),
        |id, explicit, mut bundle| {
            let prefix = format!("apps/{id}/");
            if explicit {
                mounts::overlay(&mut bundle.assets, &files);
                for (name, file) in &files {
                    live.insert(format!("{prefix}{name}"), file.clone());
                }
            }
            Ok((prefix, embedded::application(bundle)?))
        },
    )?;
    let address = options.address(if desktop.single_development_app {
        0
    } else {
        8080
    });
    http::serve(desktop.page(embedded::RUN, ""), live, address, transport).await
}
