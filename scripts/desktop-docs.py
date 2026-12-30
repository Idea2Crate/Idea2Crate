"""Check the guides for the built CLI and stage the matching distribution docs."""

import argparse
import json
import re
import shutil
import subprocess
import tomllib
from pathlib import Path
from string import Template

REPO = "https://github.com/Idea2Crate/Idea2Crate"
DEMO = "https://idea2crate.github.io/Idea2Crate/examples/notes/"
COMPATIBILITY = "https://idea2crate.github.io/Idea2Crate/#rust"


def check(path, *links):
    text = Path(path).read_text(encoding="utf-8")
    if not text.strip():
        raise SystemExit(f"{path} is empty")
    for link in links:
        if f"]({link})" not in text:
            raise SystemExit(f"{path} is missing a link to {link}")
    return text


def release_versions():
    """Read the bundled Rust version from each immutable release note."""
    versions = {}
    for note in Path("docs/releases").glob("*.md"):
        if note.stem.endswith("-security"):
            continue
        if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[a-zA-Z0-9.-]+)?", note.stem):
            raise SystemExit(f"unexpected release name: {note}")
        matches = set(re.findall(r"\bRust (\d+\.\d+\.\d+)\b", check(note)))
        if len(matches) != 1:
            raise SystemExit(f"{note} must identify one bundled Rust X.Y.Z version")
        versions[note.stem] = matches.pop()

    def order(version):
        core, _, suffix = version.partition("-")
        return (
            tuple(map(int, core.split("."))),
            not suffix,
            [
                (0, int(part)) if part.isdigit() else (1, part)
                for part in suffix.split(".")
            ],
        )

    return {v: versions[v] for v in sorted(versions, key=order, reverse=True)}


def check_sysroots(cli, rust, modes):
    report = json.loads(subprocess.check_output([cli, "sysroot", "list", "--json"]))
    kits = report["sysroots"]
    if sorted(kit["mode"] for kit in kits) != sorted(modes) or not all(
        kit["matches_rustc"] and kit["rust_version"] == rust for kit in kits
    ):
        raise SystemExit(f"expected {modes} for Rust {rust}, got {report}")


def check_guides(version, lang, other):
    quick = f"crates/idea2crate-virtual-desktop/docs/quick-start{lang}.md"
    check(
        f"README{lang}.md",
        f"README{other}.md",
        quick,
        DEMO,
        COMPATIBILITY,
        f"{REPO}/releases",
    )
    text = check(quick, f"quick-start{other}.md", COMPATIBILITY)
    sdk = "idea2crate-virtual-desktop"
    examples = re.findall(r"```toml\n(.*?)\n```", text, re.DOTALL)
    dependencies = [tomllib.loads(block).get("dependencies", {}) for block in examples]
    pins = [deps for deps in dependencies if sdk in deps]
    if not pins:
        raise SystemExit(f"{quick} is missing the SDK example")
    for deps in pins:
        dep = deps[sdk]
        if (
            not isinstance(dep, dict)
            or dep.get("version") != f"={version}"
            or dep.get("tag") != f"v{version}"
            or dep.get("git") != REPO
        ):
            raise SystemExit(f"{quick} must pin the SDK and tag for CLI {version}")
    return pins


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("output", type=Path)
    parser.add_argument("--site", metavar="REVISION")
    parser.add_argument("--release", action="store_true")
    args = parser.parse_args()
    version, output = args.version, args.output
    if check_guides(version, "", ".en") != check_guides(version, ".en", ""):
        raise SystemExit("Quick start guides must use the same SDK and dependencies")

    notes = f"docs/releases/{version}.md"
    security = f"docs/releases/{version}-security.md"
    tagged = f"{REPO}/blob/v{version}"
    check(notes, f"{tagged}/README.en.md", f"{tagged}/{security}")
    check(security, f"{tagged}/README.en.md")
    rust = tomllib.loads(Path("rust-toolchain.toml").read_text())["toolchain"][
        "channel"
    ]
    releases = release_versions()
    if args.release and releases[version] != rust:
        raise SystemExit(f"{notes} describes Rust {releases[version]}, building {rust}")
    if not args.site:
        check_sysroots(output / "bin/i2app", rust, ["threaded", "single-threaded"])
        table = [
            "# Virtual Desktop · Rust 兼容性",
            "",
            "运行应用无需 Rust。编译时用 `i2app sysroot list` 核对编译器提交和线程模式。",
            "",
            "| Virtual Desktop | Rust |",
            "| --- | --- |",
            f"| 本次构建 | {rust} |",
            *(
                f"| [v{v}]({REPO}/releases/tag/v{v}) | {r} |"
                for v, r in releases.items()
            ),
        ]
        (output / "COMPATIBILITY.md").write_text(
            "\n".join(table) + "\n", encoding="utf-8"
        )
        shutil.copyfile(notes, output / "README.md")
        shutil.copyfile(security, output / "SECURITY.md")
        return

    # Pages can reach main before the tag exists. Use the exact source revision.
    template = Template(Path("site/index.html").read_text(encoding="utf-8"))
    source = f"{REPO}/blob/{args.site}"
    rows = "\n".join(
        f'<tr><th scope="row"><a href="{source}/docs/releases/{v}.md">v{v}</a></th>'
        f"<td>{r}</td></tr>"
        for v, r in releases.items()
    )
    html = template.substitute(source=source, version=version, rust=rust, releases=rows)
    (output / "index.html").write_text(html, encoding="utf-8")
    for asset in ("style.css", "desktop.webp"):
        shutil.copyfile(Path("site") / asset, output / asset)


if __name__ == "__main__":
    main()
