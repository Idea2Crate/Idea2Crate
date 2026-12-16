---
name: idea2crate-repo-setup
description: Create a new repository's development setup or update an existing repository's AGENTS.md, contribution rules, hooks and CI when a human explicitly requests it. Do not use for ordinary application changes.
---

Run only on a human's explicit request. Projects own the resulting files.

## Establish the target

Identify the checkout and inspect its instructions, status, docs, toolchain,
hooks and CI. Derive platforms and commands from evidence. Ask about remaining
consequential choices. Before bootstrap, check installed versions, explain
automatic downloads and respect local installation approvals. Keep fresh
runner setup separate from routine checks.

For a new project, clarify the intended users, purpose, language and first
verifiable outcome as needed. Create the minimal local scaffold that supports
that outcome using the ecosystem's normal tools. Do not replace a nonempty
directory or assume that a request for local files authorizes remote creation,
publication, paid services or changes to machine-wide configuration.

For an existing project, preserve unrelated work, project-specific requirements,
working checks and existing hook integrations. Inspect actual commands before
documenting them. Resolve conflicting requirements with the user before changing
dependent rules; do not replace an existing AGENTS.md wholesale with a template.

## Prepare project-owned guidance

Adapt [the baseline](assets/AGENTS.md) to the user's requirements, retaining
applicable contribution, testing and credential rules. State that the project
maintains its own AGENTS.md, hooks and CI independently of skill updates.

Keep AGENTS.md focused on actionable instructions and verified commands. Link
existing project documentation for product behavior and architecture; do not
create a fixed docs hierarchy when the project already has a suitable one.
Remove obsolete or contradictory wording in the touched scope. Explain any
material change in meaning, especially approvals, tests and publication rules.
For Idea2Crate projects, keep release rules aligned with
[Semantic Versioning 2.0.0](https://semver.org/). Preserve each project's public
compatibility contract and publication approval process.

If hooks or CI are requested, use the target ecosystem's established tools and
keep the configuration in that repository. Pin external automation to immutable
revisions, preserve security and LFS hooks, and keep credentials out of PR jobs.
The skill itself requires no organization Secret or GitHub App. Do not add a
consumer registry, synchronization lockfile, cross-repository write credentials
or restrictions requiring future project rules to be changed elsewhere.

Trace a release from commit to download. Keep credentials out of candidate
builds, restrict signing to approved refs and jobs, then verify identity and
checksum. Preserve branch, tag and environment protections. Require specific
authorization for each destination before changing remote settings or secrets.

Project-local installations of central skills may be ignored with
`/.agents/skills/idea2crate-*/`. Preserve tracked project-owned skills; adding an
ignore rule does not remove already tracked files. Do not install this skill
into every new project unless the user requests that dependency.

## Validate and hand over

Review the final diff for lost requirements, conflicting instructions, stale
references and commands unsupported by the repository. Run existing formatting,
lint and checks appropriate to the change. For a new scaffold, run its documented
quick start or build with disposable data. Do not add tests that only assert
template wording or file layout; report unperformed checks honestly.
Check that the names of required jobs still match the project's rules and
that the regular PR path can run without deployment credentials.

Show the changed files, material policy choices and validation result. Follow
the target project's normal review and merge process; invocation does not grant
merge, release or remote administration permission. Leave the generated files
independently editable in the target repository. Never schedule an automatic
future update or treat a change in this skill as approval to rewrite projects.
