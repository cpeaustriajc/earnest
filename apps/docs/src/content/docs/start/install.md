---
title: Install
description: Install the newest release of the earnest checker, a nightly build, or build it from source.
---

The install script downloads the newest release for your machine and checks its SHA-256 against the `.sha256` file beside it. Then it installs `earnest` in `~/.local/bin`, or in `%LOCALAPPDATA%\Programs\earnest` on Windows.

```sh title="macOS and Linux"
curl -fsSL https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install.sh | sh
```

```powershell title="Windows"
irm https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install.ps1 | iex
```

With Homebrew, on macOS or Linux, install the newest release from the `cpeaustriajc/tap` tap. Homebrew checks the SHA-256 of each archive.

```sh title="Homebrew"
brew install cpeaustriajc/tap/earnest
```

Run `brew upgrade earnest` to update.

Set `EARNEST_INSTALL_DIR` to install in another folder. Run the script again to update to the newest release.

## Install a nightly build

Each night that `main` changes more than `CHANGELOG.md`, the [GitHub Releases](https://github.com/cpeaustriajc/earnest/releases) page gets two pre-releases built from that commit:

| Tag | Replaced |
|---|---|
| `v0.4.1-nightly` | Every night that `main` changes more than `CHANGELOG.md` |
| `v0.4.1-nightly.YYYYMMDD` (UTC date) | Never |

Dated releases older than 90 days are removed by the nightly workflow. A nightly has had no more checking than `main` itself. To install the newest one:

```sh title="macOS and Linux"
curl -fsSL https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install-nightly.sh | sh
```

```powershell title="Windows"
irm https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install-nightly.ps1 | iex
```

## Pin a build

Set `EARNEST_VERSION` for `install.sh` or `install.ps1` to a tag from the [GitHub Releases](https://github.com/cpeaustriajc/earnest/releases) page, such as `v0.4.1` or a dated nightly. The script downloads that release's archive for your machine and checks its SHA-256 against the `.sha256` file beside it. Every machine that names the tag gets the same binary.

```sh title="macOS and Linux"
curl -fsSL https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install.sh | EARNEST_VERSION=v0.4.1 sh
```

```powershell title="Windows"
$env:EARNEST_VERSION = 'v0.4.1'; irm https://raw.githubusercontent.com/cpeaustriajc/earnest/main/install.ps1 | iex
```

To fetch the archive yourself, download it and its `.sha256` file from `https://github.com/cpeaustriajc/earnest/releases/download/<tag>/`, keep both in one folder, and run:

```sh
sha256sum --check earnest-linux-x64-gnu.tar.gz.sha256   # Linux
shasum -a 256 --check earnest-darwin-arm64.tar.gz.sha256 # macOS
```

## Supported machines

| System | CPU |
|---|---|
| Linux with glibc 2.39 or newer | x64, ARM64 |
| macOS | Apple silicon, Intel |
| Windows | x64 |

Linux with musl has no prebuilt binary. On musl machines, build from source.

## Build from source

```sh
cargo install --git https://github.com/cpeaustriajc/earnest earnest-cli
```

From a local clone of the repository:

```sh
cargo install --path apps/earnest
```

Both install `earnest` in `~/.cargo/bin`.

## The model libraries

- **TypeScript:** A model imports `m` from `@earnestjs/model`, which is not on npm yet. The checker reads the file's text and never resolves the import on disk, so `earnest verify` works with no `node_modules`. The import matters only to your editor, TypeScript type checker, and Node.
- **Quint:** No Java and no Node. Earnest reads `.qnt` files itself, as Quint 0.33.1 reads them; mark the modules and properties to check with `/// @check`, see [Quint models](/reference/quint/). Only `earnest confirm --quint` starts Quint: for it, install Quint in the project with `npm install --save-dev @informalsystems/quint`. A `.earnest/quint/` folder left by an older build holds nothing earnest reads now, and can be deleted.
- **Rust:** A model uses the `earnest` crate. Add it from git:

  ```toml
  [dependencies]
  earnest = { git = "https://github.com/cpeaustriajc/earnest" }
  ```

When early access ends, the checker and TypeScript library will also ship on npm (`npm install --save-dev @earnestjs/cli @earnestjs/model`, then `npx earnest verify`). `@earnestjs/cli` is a small Node launcher with per-platform optional binary packages, no install script, and no runtime download. See [`packages/cli/README.md`](https://github.com/cpeaustriajc/earnest/blob/main/packages/cli/README.md) and [`packages/model/README.md`](https://github.com/cpeaustriajc/earnest/blob/main/packages/model/README.md).
