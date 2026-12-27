# Pumice plugins

A plugin adds commands, panels, content sources, server lists, crash rules, themes or texts to the
launcher. It is a folder with a `plugin.json` and, usually, one JavaScript file.

Plugins run in a small sandboxed engine (QuickJS), not in the launcher's window. There is no `fetch`,
no file system, no DOM and no Node. Everything goes through the global `pumice`, and the launcher
checks each request against what the user approved.

* Types: [index.d.ts](index.d.ts)
* Examples: [playtime-goals](../../examples/plugins/playtime-goals),
  [server-watch](../../examples/plugins/server-watch),
  [crash-rules-pack](../../examples/plugins/crash-rules-pack)
* Themes: [THEMES.md](THEMES.md)

## Your first plugin

`plugin.json`

```json
{
  "pumicePlugin": 1,
  "id": "com.example.hello",
  "name": "Hello",
  "version": "1.0.0",
  "apiVersion": "1",
  "main": "main.js",
  "permissions": { "api": ["instances:read"], "notifications": true },
  "contributes": { "commands": [{ "id": "hello", "title": "Say hello" }] }
}
```

`main.js`

```js
/// <reference path="./index.d.ts" />
pumice.commands.register("hello", async () => {
  const instances = await pumice.call("instances.list");
  await pumice.notify(`You have ${instances.length} instances`);
});
```

Link the folder from Settings, Plugins, "Load from a folder" (`plugins.devLink`). After a change, press
reload (`plugins.reload`). `pumice.log` and errors appear in the plugin's log, together with every
request that was refused.

`main.js` is one classic script in which top-level `await` works. There is no `import`: bundle
several files into one, for example with `esbuild --bundle --format=iife`.

## When a plugin runs

A plugin costs nothing until something needs it. It starts when one of its commands, panels or sources
is used, or on an event listed in `activation`:

| Event | When |
| --- | --- |
| `onStartup` | about two seconds after the launcher opens |
| `onInstance` | an instance or its content changed, or a game changed state |
| `onGame` | a game was launched or ended |
| `onCrash` | a game crashed |
| `onCommand:x`, `onPanel:x`, `onSource:x` | implied by `contributes`; listing them is optional |

The event that started the plugin is also delivered to its `pumice.on` listeners. The instance and
game events need `instances:read`.

After two minutes without work, a plugin that has no timers and no listeners is stopped. Keep state in
`pumice.storage`, not in variables. Avoid `onStartup` unless you need it.

## Permissions

Ask for as little as possible: the user sees every item before installing, the dangerous ones first.

| In `permissions` | Gives |
| --- | --- |
| `"api": ["instances:read"]` | the launcher methods with that permission |
| `"net": ["https://api.example.com/v1/*"]` | requests to matching addresses |
| `"fs": [{ "path": "$INSTANCE/config", "access": "write" }]` | files in that folder of any instance |
| `"accounts": "names"` | names and status of accounts, never tokens |
| `"notifications": true`, `"clipboard": true` | notifications; copying text |

Some things are never available: managing accounts or plugins, opening files on the computer,
starting programs, and setting Java paths, JVM arguments, wrappers or launch commands. Neither can a
plugin give a consent for the user, such as the EULA of a server or opening it to the internet.
`tasks.*` shows and stops only tasks your plugin started; the `task` event covers all, without results.

**Network.** `*` stands for the end of the path, or for sub-domains as in `https://*.example.com/*`.
Only https works, except for addresses of this computer or the local network, such as
`http://127.0.0.1:8080/*`, which must be named literally. A public name that leads to a private address
is refused, and so is a redirect to an address outside your list.

The same list covers addresses you hand to launcher methods, such as the icon of an instance.

**Files.** `$PLUGIN_DATA` is your own folder and needs no permission. `$PLUGIN` is your package, read
only. For `$INSTANCE` say which one: `pumice.fs.readText("$INSTANCE/options.txt", { instance: id })`.
The timeline takes a snapshot before you change an instance.

A refused request rejects with `error.code === "permission_denied"`. Users can take back single
permissions later, so handle it.

**Updates** that ask for more than the user approved are installed but stay off until they are
approved.

## Panels

A panel describes what to show, and the launcher draws it with its own components, so it fits every
theme. `render` returns the tree. When the user does something, `onEvent` gets the `action` of the
element, and then `render` runs again.

`location` says where it goes: `home` and `sidebar` on the start page (there is no side panel any more, since 0.3),
`instance-tab` on the page of an instance, `settings` on the page of the plugin.

```js
let count = 0;
pumice.panels.register("counter", {
  render: () => ({
    type: "card",
    title: "Counter",
    children: [
      { type: "text", text: `Pressed ${count} times` },
      { type: "button", label: "Press", action: "press", style: "primary" },
    ],
  }),
  onEvent: ({ action }) => {
    if (action === "press") count++;
  },
});
```

Elements: `text`, `heading`, `markdown`, `button`, `list`, `table`, `input`, `select`, `switch`,
`progress`, `image`, `chart`, `row`, `column`, `card`. Images come from your package
(`$PLUGIN/logo.png`) or from a data address. Call `pumice.panels.refresh(id)` when your data changed.

## Crash rules

`contributes.crashRules` lists JSON files with rules like those in
[crash-rules-pack](../../examples/plugins/crash-rules-pack/rules.json). They need no script and no
permission. A fix that calls a launcher method is only offered when your plugin has the permission for
it, and it always waits for a click.

## Limits

| | |
| --- | --- |
| Memory | 48 MB |
| Script time without a pause | 2 s |
| Answer of a command, panel or source | 30 s |
| Main script, awaits included | 10 s |
| Requests | 100 per second, 400 in a burst, 64 waiting at once |
| Timers | 256, intervals from 50 ms |
| File, request or answer | 8 MB (16 MB for `pumice.call`) |
| `$PLUGIN_DATA`, `pumice.storage` | 64 MB, 4 MB |
| Package | 24 MB, 64 MB unpacked |

A plugin that breaks the memory or time limit is stopped, and after three failures in a session it is
turned off.

## Sharing it

Zip the contents of the folder and name the file `something.pumiceplugin`. To sign it:

```sh
cargo run -p pumice-extend --example pumice-sign -- keygen my.key
cargo run -p pumice-extend --example pumice-sign -- sign my.key goals.pumiceplugin
```

`minisign` itself works too, with an Ed25519 key. Put the public key in `publicKey` **before** zipping,
and share the `.minisig` file next to the package. From then on, only you can publish updates. Keep the
key safe: without it, users have to uninstall before they can install a new version.

A signature proves who made a plugin, not that it is harmless.

### The community index

The index is one JSON file, signed as a whole:

```json
{
  "serial": 12,
  "expires": 1798761600000,
  "items": [
    {
      "id": "com.example.hello",
      "name": "Hello",
      "author": "You",
      "description": "Says hello.",
      "authorKey": "RW...",
      "versions": [
        {
          "version": "1.0.0",
          "url": "https://example.com/hello-1.0.0.pumiceplugin",
          "sha256": "...",
          "size": 2048,
          "signature": "contents of the .minisig file",
          "minLauncher": "0.1.0",
          "permissions": ["api:instances:read", "notifications"]
        }
      ]
    }
  ],
  "revoked": [{ "id": "com.example.bad", "version": "1.0.0", "reason": "Sent data it should not" }]
}
```

`permissions` holds the ids that `plugins.inspect` shows and must match the package exactly. Every
publication raises `serial` and moves `expires` forward: the launcher refuses an index older than one
it has seen, and does not install from an expired one. Without `version`, `revoked` covers all of them.
