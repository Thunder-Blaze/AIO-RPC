# Contributing to AIO-RPC

For bugs, include your operating system, Discord client, activity source, expected card and steps to reproduce. Remove personal details from logs and screenshots. Use [private reporting](SECURITY.md) for security issues.

## Local development

Install stable Rust, a native C toolchain, Bun and Node.js 20 or later. Windows builds need MSVC and the Windows SDK. See [Quick Start](README.md#quick-start) for configuration and startup.

```sh
bun install --frozen-lockfile
bun run check
bun test extension/tests integrations
bun run build
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --locked -p aio-rpc
bun scripts/smoke.ts
```

Stop any running daemon before the smoke test. It starts an isolated instance on port 47621. Live catalog tests are ignored by default because they contact external services.

## Making a change

- Keep OS code in the platform modules, site detection in extension adapters and catalog lookups in the metadata crate. Include a regression test or a small sanitized fixture when fixing a bug.
- For event or configuration changes, regenerate the shared types with `bun scripts/types.ts`. For dashboard changes, rebuild and include the tracked `ui/dist` assets.
- Keep artwork lookups opt-in. Avoid logging personal paths, prompts, credentials and private URLs.
- Update the README and the **Unreleased** section of the changelog for user-visible changes.
- Edit the [Mermaid source](docs/architecture.mmd) and regenerate its image with `mmdc -i docs/architecture.mmd -o docs/architecture.svg -b white -w 1100` using Mermaid CLI.

## Pull requests

Describe what changed, why and which checks you ran. Include screenshots for visible changes. Drafts and pull requests opened by the repository owner skip the PR test job.

For other pull requests, GitHub requires approval for fork workflows. The `pr-tests` environment also requires review by **Thunder-Blaze** before the test job starts. New commits cancel the previous run and require fresh review. Maintainers should inspect workflow and dependency changes before approving the current revision.
