# Security policy

Security fixes target the latest release and the default branch.

## Report a vulnerability

Use [GitHub private vulnerability reporting](https://github.com/Thunder-Blaze/AIO-RPC/security/advisories/new). Include the version or commit, operating system, affected component, impact and minimal reproduction steps. Please keep exploit details and personal data out of public issues and pull requests.

Remove tokens, prompts, private repository names, full paths, browsing history and identifying screenshots from reports unless essential to reproduce the problem.

## Running AIO-RPC safely

- Keep the dashboard and ingestion API on loopback. Other software running under your account may be able to submit events. Only install trusted extensions and hooks.
- A Discord Application ID is public. AIO-RPC does not need a Discord password, bot token or client secret. Keep optional catalog credentials in the daemon's environment.
- Review your preview and privacy rules before enabling publishing. Online metadata can send titles, artists or other search terms to third-party catalogs. Discord and remote image hosts can receive requests for published artwork.
- Download archives from [GitHub Releases](https://github.com/Thunder-Blaze/AIO-RPC/releases) and compare their SHA-256 digests with the published checksums.
