use crate::{Result, cli::CargoConfigOptions};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

pub const TARGET: &str = "wasm32-unknown-unknown";

#[derive(Serialize)]
pub struct Compiler {
    release: String,
    commit: String,
    pub host: String,
}

pub fn compiler() -> Result<Compiler> {
    let version = rustc(&["-vV"])?;
    let field = |name| {
        version
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .ok_or_else(|| format!("rustc did not report {name}"))
    };
    let commit = field("commit-hash: ")?;
    let host = field("host: ")?;
    if commit.len() != 40 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("rustc did not report a usable commit hash".into());
    }
    if host.is_empty()
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("rustc did not report a usable host triple".into());
    }
    Ok(Compiler {
        release: field("release: ")?.into(),
        commit: commit.into(),
        host: host.into(),
    })
}

pub fn rustc(args: &[&str]) -> Result<String> {
    let program = env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(&program)
        .env("RUSTUP_AUTO_INSTALL", "0")
        .args(args)
        .output()
        .map_err(|error| format!("could not run Rust compiler {program:?}: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustc failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

#[derive(Deserialize)]
pub struct Sysroot {
    rust_version: Option<String>,
    rustc_commit: String,
    pub filesystem_abi: u32,
    threads_abi: Option<u32>,
    pub revision: String,
}

impl Sysroot {
    fn read(path: &Path) -> Result<Self> {
        let mut info: Self = serde_json::from_slice(&fs::read(path.join("i2app-sysroot.json"))?)?;
        if !matches!(
            (info.filesystem_abi, info.threads_abi),
            (1, None) | (1 | 2, Some(1))
        ) || info.rustc_commit.len() != 40
            || !info.rustc_commit.bytes().all(|b| b.is_ascii_hexdigit())
            || info.revision.len() != 64
            || !info.revision.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("incompatible sysroot ABI or invalid revision".into());
        }
        // Releases through alpha.5 recorded only the official compiler commit.
        if info.rust_version.is_none()
            && info.rustc_commit == "b940084d7eb6a299eb4bfeb8e34901bc051e7ac4"
        {
            info.rust_version = Some("1.99.0".into());
        }
        let library = path.join("lib/rustlib").join(TARGET).join("lib");
        if !fs::read_dir(&library)?.any(|entry| {
            entry.ok().is_some_and(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                (name == "libstd.rlib" || name.starts_with("libstd-") && name.ends_with(".rlib"))
                    && entry
                        .path()
                        .metadata()
                        .is_ok_and(|file| file.is_file() && file.len() > 0)
            })
        }) {
            return Err(format!("missing Wasm standard library in {}", library.display()).into());
        }
        Ok(info)
    }

    fn label(&self) -> String {
        let version = self.rust_version.as_deref().unwrap_or("unknown");
        format!("Rust {version} ({}) {}", self.rustc_commit, self.mode())
    }

    fn mode(&self) -> &'static str {
        mode(self.threads_abi.is_some())
    }
}

fn mode(threads: bool) -> &'static str {
    if threads {
        "threaded"
    } else {
        "single-threaded"
    }
}

fn directory() -> Result<PathBuf> {
    Ok(env::current_exe()?
        .parent()
        .and_then(Path::parent)
        .ok_or("i2app executable has no installation prefix")?
        .join("share/i2app/sysroots"))
}

fn variant(commit: &str, threads: bool) -> String {
    if threads {
        format!("{commit}-threads")
    } else {
        commit.to_owned()
    }
}

fn installed() -> Result<Vec<Sysroot>> {
    let entries = match fs::read_dir(directory()?) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut kits = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if !path.join("i2app-sysroot.json").is_file() {
            continue;
        }
        match Sysroot::read(&path) {
            Ok(info) => {
                let name = variant(&info.rustc_commit, info.threads_abi.is_some());
                if path.ends_with(&name) {
                    kits.push(info);
                } else {
                    eprintln!("Ignoring {}: expected directory {name}", path.display());
                }
            }
            Err(error) => eprintln!("Ignoring {}: {error}", path.display()),
        }
    }
    kits.sort_by(|a, b| {
        a.rustc_commit
            .cmp(&b.rustc_commit)
            .then(b.threads_abi.cmp(&a.threads_abi))
    });
    Ok(kits)
}

pub fn list(json: bool) -> Result<()> {
    let kits = installed()?;
    let active = compiler().ok();
    let version = env!("CARGO_PKG_VERSION");
    let matches = |kit: &Sysroot| {
        active
            .as_ref()
            .is_some_and(|c| c.commit == kit.rustc_commit)
    };
    if json {
        let sysroots: Vec<_> = kits
            .iter()
            .map(|kit| {
                serde_json::json!({
                    "rust_version": kit.rust_version, "rustc_commit": kit.rustc_commit,
                    "mode": kit.mode(), "matches_rustc": matches(kit),
                })
            })
            .collect();
        let report = serde_json::json!({
            "cli_version": version, "target": TARGET, "rustc": active, "sysroots": sysroots
        });
        println!("{report}");
        return Ok(());
    }
    println!("i2app {version} · {TARGET}");
    if let Some(rustc) = &active {
        println!("Active rustc: {} ({})", rustc.release, rustc.commit);
    } else {
        println!("Active rustc: unavailable");
    }
    if kits.is_empty() {
        println!("No usable sysroots in {}", directory()?.display());
    }
    for kit in kits {
        let marker = if matches(&kit) {
            " [matches rustc]"
        } else {
            ""
        };
        println!("{}{marker}", kit.label());
    }
    Ok(())
}

pub fn resolve(compiler: &Compiler, options: &CargoConfigOptions) -> Result<(PathBuf, Sysroot)> {
    let threads = !options.single_threaded;
    let path = match &options.sysroot {
        Some(path) => path.clone(),
        None => directory()?.join(variant(&compiler.commit, threads)),
    };
    let reason = match Sysroot::read(&path) {
        Ok(info)
            if info.rustc_commit == compiler.commit && info.threads_abi.is_some() == threads =>
        {
            return Ok((path.canonicalize()?, info));
        }
        Ok(info) => format!("found {}", info.label()),
        Err(error) => error.to_string(),
    };
    let available = installed()?.iter().map(Sysroot::label).collect::<Vec<_>>();
    let bundled = if available.is_empty() {
        "none".into()
    } else {
        available.join("\n         ")
    };
    Err(format!(
        "no usable {} sysroot for rustc {} ({}) at {}: {reason}\n\
         Bundled: {bundled}\n\
         Run 'i2app sysroot list' or check https://idea2crate.github.io/Idea2Crate/#rust\n\
         Set RUSTUP_TOOLCHAIN for both i2app and Cargo, or pass --sysroot DIRECTORY \
         for this compiler and mode.",
        mode(threads),
        compiler.release,
        compiler.commit,
        path.display()
    )
    .into())
}
