use crate::{
    Result,
    cli::CargoConfigOptions,
    sysroot::{self, TARGET},
};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

const LINKER: &str = "I2APP_RUST_LLD";

pub fn print_path(options: CargoConfigOptions) -> Result<()> {
    let executable = env::current_exe()?;
    for name in ["CARGO_ENCODED_RUSTFLAGS", "RUSTFLAGS"] {
        if env::var_os(name).is_some() {
            return Err(format!("unset {name} so Cargo can load the target rustflags").into());
        }
    }
    let compiler = sysroot::compiler().map_err(|error| {
        format!("{error}\nRun 'i2app sysroot list' to see the bundled versions.")
    })?;
    let (sysroot, info) = sysroot::resolve(&compiler, &options)?;
    let compiler_sysroot = PathBuf::from(sysroot::rustc(&["--print", "sysroot"])?.trim());
    let linker = compiler_sysroot
        .join("lib/rustlib")
        .join(compiler.host)
        .join("bin")
        .join(format!("rust-lld{}", env::consts::EXE_SUFFIX));
    if !linker.is_file() {
        return Err(format!("Rust's Wasm linker was not found at {}", linker.display()).into());
    }
    let mut rustflags = vec![
        "--sysroot".to_owned(),
        utf8_path(&sysroot)?.to_owned(),
        format!("-Clinker={}", utf8_path(&executable)?),
        "-Clinker-flavor=wasm-ld".to_owned(),
        // The sysroot can be updated in place without changing the compiler commit.
        format!("--cfg=i2app_sysroot=\"{}\"", info.revision),
    ];
    rustflags.push("-Clink-arg=--export=i2app_mount_buffer_v1".into());
    rustflags.push(format!(
        "-Clink-arg=--export=i2app_mount_file_v{}",
        info.filesystem_abi
    ));
    if !options.single_threaded {
        rustflags.extend(
            [
                "-Ctarget-feature=+atomics,+bulk-memory,+mutable-globals",
                // Stable rustc otherwise hides the atomics cfg from ordinary dependencies.
                "-Aexplicit_builtin_cfgs_in_flags",
                "--cfg=target_feature=\"atomics\"",
                "-Cpanic=abort",
                "-Clink-arg=--shared-memory",
                "-Clink-arg=--import-memory",
                "-Clink-arg=--max-memory=1073741824",
                "-Clink-arg=--export=__wasm_init_tls",
                "-Clink-arg=--export=__tls_size",
                "-Clink-arg=--export=__tls_align",
                "-Clink-arg=--export=__tls_base",
                "-Clink-arg=--export=i2app_run_thread_v1",
            ]
            .map(str::to_owned),
        );
    }
    let bootstrap = if !options.single_threaded {
        // These bindings currently use unstable TLS attributes on threaded Wasm.
        "RUSTC_BOOTSTRAP = { value = \"wasm_bindgen,js_sys\", force = true }\n"
    } else {
        ""
    };
    let config = format!(
        "[target.{TARGET}]\nrustflags = {}\n\n[env]\n{LINKER} = {{ value = {}, force = true }}\n{bootstrap}",
        serde_json::to_string(&rustflags)?,
        serde_json::to_string(utf8_path(&linker)?)?
    );
    let directory = cargo_home()?.join("i2app");
    fs::create_dir_all(&directory)?;
    let checksum: String = Sha256::digest(&config)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let destination = directory.canonicalize()?.join(format!("{checksum}.toml"));
    if fs::read_to_string(&destination).ok().as_deref() != Some(&config) {
        let mut staging = tempfile::NamedTempFile::new_in(&directory)?;
        staging.write_all(config.as_bytes())?;
        staging.persist(&destination)?;
    }
    println!("{}", destination.display());
    Ok(())
}

fn cargo_home() -> Result<PathBuf> {
    if let Some(base) = env::var_os("CARGO_HOME") {
        return Ok(base.into());
    }
    let home = env::home_dir().ok_or("could not find Cargo home; set CARGO_HOME")?;
    Ok(home.join(".cargo"))
}

// rustc invokes this same executable as the linker. Set the dynamic library
// search path here, after Cargo has set its own paths for the compiler process.
pub fn run_linker() -> Option<Result<i32>> {
    let linker = PathBuf::from(env::var_os(LINKER)?);
    let mut args = env::args_os().skip(1);
    if args.next()?.as_os_str() != "-flavor" || args.next()?.as_os_str() != "wasm" {
        return None;
    }
    Some(link(&linker))
}

fn link(linker: &Path) -> Result<i32> {
    let mut command = Command::new(linker);
    command.args(env::args_os().skip(1));
    let variable = match env::consts::OS {
        "macos" => Some("DYLD_FALLBACK_LIBRARY_PATH"),
        "linux" => Some("LD_LIBRARY_PATH"),
        _ => None,
    };
    if let Some(variable) = variable {
        let compiler_lib = linker.ancestors().nth(4).ok_or("invalid rust-lld path")?;
        let previous = env::var_os(variable).unwrap_or_default();
        let search = env::join_paths(
            std::iter::once(compiler_lib.to_path_buf())
                .chain(env::split_paths(&previous).filter(|path| !path.as_os_str().is_empty())),
        )?;
        command.env(variable, search);
    }
    Ok(command.status()?.code().unwrap_or(1))
}

fn utf8_path(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| format!("path is not UTF-8: {}", path.display()).into())
}
