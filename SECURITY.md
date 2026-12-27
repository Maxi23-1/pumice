# Security

## Reporting

Please report vulnerabilities privately through
[GitHub security advisories](https://github.com/Maxi23-1/pumice/security/advisories/new), not in public issues.
Include the version, the steps and the impact. You will get an answer within a week.

## What we protect

* **Accounts.** Tokens are encrypted with a key held by the system keychain. No API method, event, log or plugin can
  read them. See [docs/microsoft-login.md](docs/microsoft-login.md).
* **Your files.** Archives and modpacks cannot write outside the instance. Edits to worlds and configurations are backed up.
* **The webview.** It has no network access and no file access. Everything goes through one command into the Rust
  core. Content from the internet is rendered without scripts.
* **Plugins.** Each one runs in its own engine and holds only the permissions you approved, checked in Rust on
  every call. See [sdk/plugin/README.md](sdk/plugin/README.md).

## What we cannot protect you from

Mods are programs. A malicious mod runs with your user's rights, like in any other launcher. Install mods from sources
you trust.

## Supported versions

Only the latest release receives fixes.
