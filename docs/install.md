# Installing Pumice

Get the newest version from the [releases page](https://github.com/Maxi23-1/pumice/releases/latest). You need a
Microsoft account that owns Minecraft: Java Edition. You do not need Java: Pumice downloads the right one.

| System | File | Notes |
| --- | --- | --- |
| Windows 10 and 11, 64 bit | `Pumice_x.y.z_x64-setup.exe` | Installs for your user, no administrator needed |
| Windows on ARM | `Pumice_x.y.z_arm64-setup.exe` | |
| Windows, nothing to install | `Pumice_x.y.z_x64_portable.zip` | [Portable](#portable): unpack it and open it, also from a USB drive |
| Windows, managed computers | `Pumice_x.y.z_x64_en-US.msi` | For deployment tools |
| macOS 12 or newer, Apple silicon | `Pumice_x.y.z_aarch64.dmg` | See below |
| macOS 12 or newer, Intel | `Pumice_x.y.z_x64.dmg` | See below |
| Debian, Ubuntu, Mint | `pumice_x.y.z_amd64.deb` or `arm64` | `sudo apt install ./pumice_*.deb` |
| Fedora, openSUSE | `pumice-x.y.z-1.x86_64.rpm` or `aarch64` | `sudo dnf install ./pumice-*.rpm` |
| Any other Linux | `Pumice_x.y.z_amd64.AppImage` or `aarch64` | Make it executable and run it |
| Command line only | `pumice-cli-x.y.z-<system>` | One file, see [cli.md](cli.md) |

## "Windows protected your PC"

Pumice is not signed with a paid certificate yet, so Windows may show a warning the first time. Choose
**More info**, then **Run anyway**. You can check the download first:

```powershell
Get-FileHash .\Pumice_0.1.0_x64-setup.exe
```

The result must be the one in `SHA256SUMS` on the releases page. The files for macOS, Linux and Windows on ARM are also attested by
GitHub, which proves that they were built from the public source: `gh attestation verify <file> --repo Maxi23-1/pumice`. The files
for Windows x64 are built on the computer of the maintainer with
[scripts/release-windows.sh](../scripts/release-windows.sh) and have no such proof; updates of every system are checked against
the signing key of Pumice.

## "Pumice is damaged and can't be opened" on macOS

The app is not notarised by Apple yet. After moving it to Applications, run this once:

```sh
xattr -dr com.apple.quarantine /Applications/Pumice.app
```

## Linux needs

* WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`); the packages ask for it by themselves.
* A keyring such as GNOME Keyring or KWallet to keep sign-ins. Without one, Pumice asks before it stores them
  in an encrypted file.
* If the window stays empty, start it with `WEBKIT_DISABLE_DMABUF_RENDERER=1`. Pumice sets this by itself for NVIDIA drivers
  and for systems without `libGLESv2`.

## CurseForge

CurseForge works without an account or a key. Pumice asks a public mirror of its catalogue, and the files come from
CurseForge itself. If the mirror is down, everything else keeps working.

Some authors only allow downloads from their own page. Pumice then looks for the same file on Modrinth. If it is not
there, it opens the page for you and adds the file as soon as it is in your Downloads folder.

If you have a key of your own from [console.curseforge.com](https://console.curseforge.com), you can enter it in
**Settings, Downloads, Advanced**. Pumice then asks CurseForge directly. The key is kept in the keychain of your system.

## Portable

Download `Pumice_x.y.z_x64_portable.zip`, unpack **the whole folder** wherever you like and open `Pumice-Portable.exe`.
Instances, worlds, settings, Java and even the files of the web view are kept in the `data` folder beside it. Nothing
is installed and nothing is left on the computer, so it can live on a USB drive. It does not get in the way of an
installed Pumice either: they have separate data and can both be open.

* It updates itself with a click, like the installed one.
* Sign-ins are locked to the computer where you made them, in case the drive is lost. On another computer you sign in
  again; everything else is there.
* `pumice://` links in web pages keep opening the installed Pumice, not the portable one.
* It needs the WebView2 runtime of Microsoft, which Windows 11 and an updated Windows 10 already have.

On Linux, put an empty file called `pumice-portable` next to the AppImage and it does the same.

## Updating

Pumice looks for new versions when it starts, if you allow it, and installs them only when you click. Updates
are signed. Packages from `.deb` and `.rpm` are updated by installing the new package.

## Removing it

Uninstall it like any other program. Your instances stay in the data folder until you delete it yourself; its
path is in Settings, About.

## Build it yourself

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) 24 and the
[system packages that Tauri lists](https://tauri.app/start/prerequisites/).

```sh
git clone https://github.com/Maxi23-1/pumice && cd pumice/apps/desktop
npm ci
npx tauri build
```

Microsoft sign-in needs an application id: see [microsoft-login.md](microsoft-login.md).
