# Contributing to Idea2Crate

This repository maintains Idea2Crate Virtual Desktop and reusable skills. Report
application-specific problems in the application's repository. Start with the
[project overview](README.md) if you are deciding where a change belongs.

## Report a problem

For Virtual Desktop, include the revision you tested, the relevant Rust, egui and
`wasm-bindgen` versions, and the command or browser action that failed. A small
reproduction with generated data makes it easier to confirm the problem. For a
skill, include its name, the expected outcome, and the step where it fell short.
Remove credentials, personal data and private screenshots before sharing.

## Submit a change

Describe the user problem, the proposed change, and how you verified it. For a
new feature or a public API change, discuss its intended use and compatibility
before writing a large patch. See [development](docs/project.md) for the
toolchain and required checks.

For Virtual Desktop launcher, bundle or input changes, run the browser suite against
the compiled CLI. For a skill change, validate the skill and try it on a
representative task. Link the issue when there is one.

Agent assistance is welcome. The person submitting a change is responsible
for understanding it, checking its behavior and licensing, and responding to
review.
