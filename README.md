# Idea2Crate

Reusable tools, skills and templates for turning ideas into working, verifiable
software with agents. Independent products live in their own repositories.
Projects have their own goals and designs; replicating an existing product is
outside our scope. Reuse compatible open-source components with attribution.

[Snip2Pin](https://github.com/Idea2Crate/Snip2Pin) is our desktop app for capturing
and pinning screen regions. [Try it in your browser](https://idea2crate.github.io/Snip2Pin/).

Each repository maintains its own `AGENTS.md`, hooks and CI. Use these resources
when needed; this repository does not synchronize or enforce project rules.

## Available resources

| Resource | Purpose |
| --- | --- |
| [Idea2Crate Virtual Desktop](crates/idea2crate-virtual-desktop/) | Run egui apps in the browser, observe controls and test real input in isolated instances |
| [Notes example](examples/notes/) | Build an egui app for WASM and run it on Virtual Desktop |
| [System Settings](apps/system-settings/) | Installable app for wallpaper and application management through the Virtual Desktop settings API |
| [idea2crate-virtual-desktop](skills/idea2crate-virtual-desktop/SKILL.md) | Integrate the Virtual Desktop while sharing application initialization across native and browser hosts |
| [idea2crate-repo-setup](skills/idea2crate-repo-setup/SKILL.md) | Create a project or update its development rules when explicitly invoked |

Virtual Desktop 1.0.0-alpha.2 has a [local desktop archive](https://github.com/Idea2Crate/Idea2Crate/releases/tag/v1.0.0-alpha.2)
and an [online Notes example](https://idea2crate.github.io/Idea2Crate/).
For Rust integration, use the Git tag `v1.0.0-alpha.2` and follow the
[quick start](crates/idea2crate-virtual-desktop/docs/quick-start.md).

## Repository setup skill

[`idea2crate-repo-setup`](skills/idea2crate-repo-setup/SKILL.md) creates a new
project's development setup or updates an existing project's instructions and
checks. Invoke it explicitly; it is not part of ordinary application changes.
It adapts a baseline to the project and preserves existing project requirements.

Examples:

```text
Use $idea2crate-repo-setup to prepare a new Rust library from this idea:
<purpose and intended users>. Create local files only.

Use $idea2crate-repo-setup to update this repository's contribution rules.
Keep its product requirements and existing checks; show the resulting diff.
```

## Project-local installation

Ask your agent's skill installer to install from:

- Repository: `Idea2Crate/Idea2Crate`.
- Path: `skills/idea2crate-virtual-desktop` for application integration and browser
  testing, or `skills/idea2crate-repo-setup` for project setup.
- Revision: a full reviewed commit SHA.
- Destination: the target repository's `.agents/skills/` directory.

For Codex, use the bundled `skill-installer` with those inputs. The helper accepts
`--repo`, `--path`, `--ref` and `--dest`; have the agent locate its bundled script
rather than putting a machine-specific script path into project instructions.
Downloading the skill does not require a persistent clone of this repository.
The installer may download a repository archive to extract the selected path.

Add this rule to the target project's `.gitignore`:

```gitignore
/.agents/skills/idea2crate-*/
```

Installed skills are local dependencies, not project contributions. Preserve
their bundled `LICENSE`. Do not overwrite an existing installation or local
edits without inspection. Updating an installed skill does not itself update
project rules: a human must invoke it for that task. Project-owned skills with
other names can remain tracked normally. New clones and worktrees need their own
local installation.

The repository setup skill needs no custom installer, package publication,
organization Secret, GitHub App, consumer registry or synchronization workflow.
Projects decide when to use it and own the resulting files.

## Adding reusable tools

Add a tool or template when an actual task needs it. Document its purpose,
inputs, outputs, dependencies and verification alongside it. Keep standalone
products in separate repositories rather than growing this into a shared
application runtime. Skills may bundle supporting scripts when they are useful
to that workflow.

See [contributing](CONTRIBUTING.md) to report a problem or propose a change.
The [development guide](docs/project.md) lists the repository checks.
