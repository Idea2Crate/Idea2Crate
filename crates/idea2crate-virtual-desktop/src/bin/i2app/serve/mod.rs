//! Host a desktop session or a standalone site over HTTP.
mod desktop;
mod http;

use crate::{Result, cli::RunOptions, mounts, package, site};

pub(super) fn run(options: RunOptions) -> Result<()> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run_apps(options))
}

async fn run_apps(options: RunOptions) -> Result<()> {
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
    let mut packages = Vec::new();
    let mut development = Vec::new();
    for path in &options.apps {
        let open_error = |error| format!("could not open {}: {error}", path.display());
        if package::is_installable(path).map_err(open_error)? {
            packages.push(path.clone());
            continue;
        }
        let bundle = package::open_for_serve(path, &options.bindings).map_err(open_error)?;
        let address = options.address(0);
        if !address.ip().is_loopback() || bundle.entry == package::SITE_INDEX {
            if !single {
                return Err("multiple apps require Web apps and a loopback address".into());
            }
            if options.screen_capture {
                return Err("--screen-capture requires a Web app on a loopback address".into());
            }
            let assets = site::assets(bundle, &files)?;
            return http::serve(assets, files, address).await;
        }
        development.push(desktop::DevelopmentApp::new(
            development.len(),
            path,
            bundle,
            files.clone(),
            options.screen_capture,
        ));
    }
    if options.screen_capture && (!single || development.is_empty()) {
        return Err("set --screen-capture when packing apps for the desktop".into());
    }
    let default_port = if single && !development.is_empty() {
        0
    } else {
        8080
    };
    desktop::serve(&packages, development, files, options.address(default_port)).await
}
