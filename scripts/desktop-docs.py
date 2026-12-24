"""Check the guides for the built CLI and stage the matching distribution docs."""

import argparse
import re
import shutil
import tomllib
from pathlib import Path
from string import Template

REPO = "https://github.com/Idea2Crate/Idea2Crate"
DEMO = "https://idea2crate.github.io/Idea2Crate/examples/notes/"


def check(path, *links):
    text = Path(path).read_text(encoding="utf-8")
    if not text.strip():
        raise SystemExit(f"{path} is empty")
    for link in links:
        if f"]({link})" not in text:
            raise SystemExit(f"{path} is missing a link to {link}")
    return text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("output", type=Path)
    parser.add_argument("--site", metavar="REVISION")
    args = parser.parse_args()
    version, output = args.version, args.output
    for guide, other in [("README.md", "README.en.md"), ("README.en.md", "README.md")]:
        check(guide, other, DEMO, f"{REPO}/releases")

    quick = "crates/idea2crate-virtual-desktop/docs/quick-start.md"
    examples = re.findall(r"```toml\n(.*?)\n```", check(quick), re.DOTALL)
    sdk = "idea2crate-virtual-desktop"
    dependencies = [tomllib.loads(block).get("dependencies", {}) for block in examples]
    pins = [deps[sdk] for deps in dependencies if sdk in deps]
    if not pins or any(
        not isinstance(dep, dict)
        or dep.get("version") != f"={version}"
        or dep.get("tag") != f"v{version}"
        or dep.get("git") != REPO
        for dep in pins
    ):
        raise SystemExit(f"{quick} must pin the SDK and tag for CLI {version}")

    notes = f"docs/releases/{version}.md"
    security = f"docs/releases/{version}-security.md"
    tagged = f"{REPO}/blob/v{version}"
    check(notes, f"{tagged}/README.en.md", f"{tagged}/{security}")
    check(security, f"{tagged}/README.en.md")
    if not args.site:
        shutil.copyfile(notes, output / "README.md")
        shutil.copyfile(security, output / "SECURITY.md")
        return

    # Pages can reach main before the tag exists. Use the exact source revision.
    template = Template(Path("site/index.html").read_text(encoding="utf-8"))
    html = template.substitute(source=f"{REPO}/blob/{args.site}", version=version)
    (output / "index.html").write_text(html, encoding="utf-8")
    for asset in ("style.css", "desktop.webp"):
        shutil.copyfile(Path("site") / asset, output / asset)


if __name__ == "__main__":
    main()
