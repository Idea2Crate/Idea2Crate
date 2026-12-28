use clap::{
    Args, Parser, Subcommand,
    builder::{NonEmptyStringValueParser, PathBufValueParser, TypedValueParser},
};
use std::{
    ffi::OsStr,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use crate::{mounts::FileMapping, package};

#[derive(Parser)]
#[command(
    name = env!("CARGO_BIN_NAME"),
    version,
    about = "Package and run egui apps with Idea2Crate Virtual Desktop"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Run the virtual desktop with applications
    ///
    /// Direct .wasm input requires a matching wasm-bindgen version.
    Run(RunOptions),

    /// Package a WASM app or existing wasm-bindgen web bindings
    ///
    /// Direct .wasm input requires a matching wasm-bindgen version.
    Pack(PackOptions),

    /// Export a desktop or a standalone application for static hosting
    ///
    /// Includes a .nojekyll file for GitHub Pages. Direct .wasm input requires a matching wasm-bindgen version.
    ExportSite(ExportSiteOptions),

    /// Print the Cargo config path for a matching Virtual Desktop Rust standard library
    CargoConfig(CargoConfigOptions),

    /// Inspect the Virtual Desktop Rust standard libraries
    #[command(subcommand)]
    Sysroot(SysrootCommand),
}

#[derive(Subcommand)]
pub enum SysrootCommand {
    /// List bundled Wasm standard libraries and the active Rust compiler
    List {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
}

#[derive(Args)]
pub struct CargoConfigOptions {
    /// Use a specific extracted sysroot instead of the one beside the installation
    #[arg(long, value_name = "DIRECTORY")]
    pub sysroot: Option<PathBuf>,
    /// Use a single-threaded sysroot for hosts without cross-origin isolation
    #[arg(long)]
    pub single_threaded: bool,
}

#[derive(Args)]
pub struct ExportSiteOptions {
    #[command(flatten)]
    pub input: AppInputs,
    #[command(flatten)]
    pub copy: CopyOptions,

    /// Include the full desktop even with a single input (automatic for zero or multiple apps)
    #[arg(long, conflicts_with = "name")]
    pub desktop: bool,

    /// New or empty directory for the complete desktop site
    #[arg(short, long, value_name = "DIRECTORY")]
    pub output: PathBuf,

    /// Use isolation headers from the host without registering a Service Worker
    #[arg(long)]
    pub no_service_worker: bool,

    /// Generate a public demo page with this title from .wasm or Web .js input
    #[arg(long, value_parser = NonEmptyStringValueParser::new(), conflicts_with_all = ["open", "no_open"])]
    pub name: Option<String>,

    /// HTTPS link to the application download
    #[arg(long, requires = "name", value_name = "URL")]
    pub download: Option<String>,

    /// Add a link to About on the desktop or to the standalone footer. Repeat for each link.
    #[arg(long, num_args = 2, value_names = ["LABEL[|ZH_LABEL]", "URL_OR_FILE"])]
    pub link: Vec<String>,
}

#[derive(Args)]
pub struct AppInputs {
    #[command(flatten)]
    pub bindings: BindingOptions,

    /// Start a bundled app by ID or short name (e.g. notes). Repeat for more apps.
    #[arg(long, value_name = "APP_ID")]
    pub open: Vec<String>,

    /// Add this input to the desktop without launching it. Repeat for each such input.
    #[arg(long, value_name = "APP", value_parser = PathBufValueParser::new().try_map(parse_app_path))]
    pub no_open: Vec<PathBuf>,

    /// Start each desktop page with clipboard sharing limited to that page
    #[arg(long)]
    pub no_system_clipboard: bool,

    /// Apps to open on startup: .i2app packages or a single .wasm or .js input.
    #[arg(
        value_name = "APP",
        value_parser = PathBufValueParser::new().try_map(parse_app_path)
    )]
    pub apps: Vec<PathBuf>,
}

impl AppInputs {
    pub fn is_empty(&self) -> bool {
        self.apps.is_empty() && self.no_open.is_empty()
    }
}

#[derive(Args)]
pub struct RunOptions {
    #[command(flatten)]
    pub input: AppInputs,

    /// Mount a host file or directory at a relative app path. Repeat for each mount.
    #[arg(short = 'm', long = "mount", value_name = "SOURCE:LOGICAL_PATH", value_parser = FileMapping::parse)]
    pub mounts: Vec<FileMapping>,

    /// IPv4 or IPv6 address, or localhost
    #[arg(short, long, value_name = "ADDRESS", default_value = "127.0.0.1", value_parser = parse_bind, overrides_with = "bind")]
    bind: IpAddr,

    /// Hostname or IP address used by browsers. Defaults to the connected IP.
    #[arg(long)]
    pub host: Option<String>,

    /// PEM certificate chain trusted by the browser for the HTTPS hostname
    #[arg(long, requires_all = ["host", "tls_key"], value_name = "PEM")]
    pub tls_cert: Option<PathBuf>,

    /// PEM private key for the HTTPS certificate
    #[arg(long, requires_all = ["host", "tls_cert"], value_name = "PEM")]
    pub tls_key: Option<PathBuf>,

    /// Listen on this port. The desktop defaults to 8080; use 0 for an unused port
    #[arg(short, long)]
    port: Option<u16>,
}

impl RunOptions {
    pub fn address(&self, default_port: u16) -> SocketAddr {
        SocketAddr::new(self.bind, self.port.unwrap_or(default_port))
    }
}

fn parse_app_path(path: PathBuf) -> std::result::Result<PathBuf, &'static str> {
    match path.extension().and_then(OsStr::to_str) {
        Some("wasm" | "js" | package::EXTENSION) => Ok(path),
        _ => Err("expected a .wasm, .js, or .i2app app path"),
    }
}

fn parse_bind(value: &str) -> std::result::Result<IpAddr, &'static str> {
    if value.eq_ignore_ascii_case("localhost") {
        return Ok(Ipv4Addr::LOCALHOST.into());
    }
    let value = value
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(value);
    value
        .parse::<IpAddr>()
        .map(|address| address.to_canonical())
        .map_err(|_| "expected an IPv4 or IPv6 address, or localhost")
}

#[derive(Args)]
pub struct BindingOptions {
    /// Executable used to generate bindings from a .wasm input
    #[arg(long, value_name = "PATH", default_value = "wasm-bindgen")]
    pub wasm_bindgen: PathBuf,

    /// Expected wasm-bindgen version, or metadata for prebuilt bindings
    #[arg(long, value_name = "VERSION", value_parser = NonEmptyStringValueParser::new())]
    pub wasm_bindgen_version: Option<String>,
}

#[derive(Args)]
pub struct CopyOptions {
    /// Copy a file or directory into the output at a relative app path. Repeat for each source.
    #[arg(short = 'c', long = "copy", value_name = "SOURCE:LOGICAL_PATH", value_parser = FileMapping::parse)]
    pub files: Vec<FileMapping>,
}

#[derive(Args)]
pub struct PackOptions {
    #[command(flatten)]
    pub bindings: BindingOptions,
    #[command(flatten)]
    pub copy: CopyOptions,

    /// A compiled .wasm or generated .js entry
    #[arg(value_name = "INPUT")]
    pub source: PathBuf,

    /// Output .i2app path. Defaults to the input filename with an .i2app extension
    #[arg(short, long, value_name = "OUTPUT")]
    pub output: Option<PathBuf>,

    /// Record the application version in the bundle
    #[arg(long, value_name = "VERSION", value_parser = NonEmptyStringValueParser::new())]
    pub app_version: Option<String>,

    /// Stable application ID for drag-and-drop installation
    #[arg(long, requires_all = ["name", "app_version"])]
    pub app_id: Option<String>,

    /// Desktop display name
    #[arg(long, requires = "app_id", value_parser = NonEmptyStringValueParser::new())]
    pub name: Option<String>,

    /// PNG icon displayed by the desktop
    #[arg(long, requires = "app_id", value_name = "PNG")]
    pub icon: Option<PathBuf>,

    /// Request permission to change desktop appearance after installation
    #[arg(long, requires = "app_id")]
    pub desktop_settings: bool,
}
