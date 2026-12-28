"""Build the i2app sysroot from the matching official rust-src distribution."""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

TARGET = "wasm32-unknown-unknown"
RUST_COMMIT = "4fe83d837d4fb63f0c49e9bf5c74ea07cb8ced25"
BROWSER_SYSROOT = Path(__file__).resolve().parents[1] / "src/platform/browser/sysroot"
SOURCE = BROWSER_SYSROOT / "virtual_fs.rs"
THREADS = BROWSER_SYSROOT / "virtual_thread.rs"
WORKSPACE = BROWSER_SYSROOT / "virtual_workspace.rs"
MOUNT = BROWSER_SYSROOT / "virtual_mount.rs"


def replace_once(path, before, after):
    source = path.read_text()
    if source.count(before) != 1:
        raise ValueError(f"unexpected Rust source at {path}: {before}")
    path.write_text(source.replace(before, after, 1))


def build(source, destination, threads):
    if (source / "git-commit-hash").read_text().strip() != RUST_COMMIT:
        raise ValueError(f"use the official rust-src distribution for {RUST_COMMIT}")
    release = (source / "version").read_text().partition(" ")[0].strip()
    version = subprocess.check_output(["rustc", "-vV"], text=True)
    if not {f"commit-hash: {RUST_COMMIT}", f"release: {release}"}.issubset(
        version.splitlines()
    ):
        raise ValueError(f"use the official Rust {release} toolchain")
    dest = destination / (f"{RUST_COMMIT}-threads" if threads else RUST_COMMIT)
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.exists():
        raise ValueError(f"output already exists: {dest}")

    with tempfile.TemporaryDirectory(
        prefix=".i2app-sysroot-", dir=dest.parent
    ) as scratch:
        scratch = Path(scratch)
        library = scratch / "library"
        shutil.copytree(source / "rust-src/lib/rustlib/src/rust/library", library)
        shutil.copyfile(SOURCE, library / "std/src/sys/fs/unsupported.rs")
        flags = [
            "-Zforce-unstable-if-unmarked",
            f"--remap-path-prefix={scratch}=/rust/i2app",
            "--check-cfg=cfg(i2app_workspace)",
        ]
        if threads:
            std = library / "std/src"
            shutil.copyfile(THREADS, std / "sys/thread/unsupported.rs")
            shutil.copyfile(WORKSPACE, std / "sys/fs/virtual_workspace.rs")
            shutil.copyfile(MOUNT, std / "sys/fs/virtual_mount.rs")
            lifecycle = std / "thread/lifecycle.rs"
            replace_once(
                lifecycle,
                "    let stack_size = stack_size.unwrap_or_else(|| {",
                "    if scope_data.is_some() && !imp::Thread::can_block() {\n"
                "        return Err(io::Error::UNSUPPORTED_PLATFORM);\n"
                "    }\n"
                "    let stack_size = stack_size.unwrap_or_else(|| {",
            )
            replace_once(
                lifecycle,
                "        Arc::strong_count(&self.packet) == 1",
                "        self.native.is_finished() && Arc::strong_count(&self.packet) == 1",
            )
            flags.extend(
                [
                    "-Ctarget-feature=+atomics,+bulk-memory,+mutable-globals",
                    "--cfg=i2app_workspace",
                ]
            )
        environment = os.environ.copy()
        for name in [
            "CARGO_TARGET_DIR",
            "RUSTFLAGS",
            "RUSTC_WRAPPER",
            "RUSTC_WORKSPACE_WRAPPER",
        ]:
            environment.pop(name, None)
        # Only the std builder uses bootstrap. Applications use normal Cargo and rustc.
        environment.update(
            RUSTC_BOOTSTRAP="1",
            CARGO_PROFILE_DIST_PANIC="abort",
            CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags),
        )
        command = [
            "cargo",
            "build",
            "--locked",
            "--offline",
            "--lib",
            "-p",
            "sysroot",
            "--target",
            TARGET,
            "--profile",
            "dist",
            "--no-default-features",
            "--message-format",
            "json",
        ]
        completed = subprocess.run(
            command,
            cwd=library,
            env=environment,
            text=True,
            stdout=subprocess.PIPE,
        )
        kit = scratch / "sysroot"
        lib = kit / "lib/rustlib" / TARGET / "lib"
        lib.mkdir(parents=True)
        for line in completed.stdout.splitlines():
            artifact = json.loads(line)
            if artifact.get("reason") != "compiler-artifact":
                if artifact.get("reason") == "compiler-message":
                    print(
                        artifact["message"]["rendered"]
                        or artifact["message"]["message"]
                    )
                continue
            for filename in map(Path, artifact["filenames"]):
                if filename.suffix == ".rlib":
                    shutil.copyfile(filename, lib / filename.name)
        completed.check_returncode()
        stdlib = lib / "libstd.rlib"
        if not stdlib.is_file():
            raise ValueError("Cargo did not produce a standard library")
        for name in ("LICENSE-APACHE", "LICENSE-MIT", "COPYRIGHT"):
            shutil.copyfile(source / name, kit / name)
        revision = hashlib.sha256(stdlib.read_bytes()).hexdigest()
        metadata = {
            "rust_version": release,
            "rustc_commit": RUST_COMMIT,
            "filesystem_abi": 2 if threads else 1,
            "revision": revision,
        }
        if threads:
            metadata["threads_abi"] = 1
        (kit / "i2app-sysroot.json").write_text(
            json.dumps(metadata) + "\n", encoding="utf-8"
        )
        kit.rename(dest)
    print(dest)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "rust_source", type=Path, help="extracted official rust-src archive root"
    )
    parser.add_argument("output", type=Path, help="directory for versioned sysroots")
    parser.add_argument(
        "--single-threaded",
        action="store_true",
        help="build without Web Worker threads",
    )
    args = parser.parse_args()
    try:
        build(
            args.rust_source.resolve(), args.output.resolve(), not args.single_threaded
        )
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"build.py: {error}\n")
