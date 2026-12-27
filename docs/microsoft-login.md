# Microsoft sign-in

How to make "Sign in with Microsoft" work in a build of Pumice.

Pumice needs an *application (client) id* registered in Azure and approved by Mojang. It is not a secret, but it belongs to whoever registered it. Pumice does not contain anyone else's id, and it does not fall back to one: a build without an id says that sign-in is not configured and keeps working for people who confirm that they own the game.

You do this once. Expect about 20 minutes of work, plus the time Mojang takes to review.

## 1. Register the application

Microsoft renames these pages from time to time. If a label is different, look for the closest one.

1. You need a Microsoft account with a directory (tenant). A bare personal account has not been enough since June 2024. Signing up for Azure at <https://azure.microsoft.com> creates one, and may ask for a card.
2. Open <https://entra.microsoft.com>, then **Entra ID > App registrations > New registration**.
3. **Name**: `Pumice`. Mojang refuses names that contain Mojang, Minecraft, Microsoft, Live, Xbox, Discord or Hypixel.
4. **Supported account types**: *Personal accounts only*.
5. Register, then open **Authentication**:
   * Add the platform **Mobile and desktop applications** with the redirect URI `http://localhost`. Type exactly that, without a port and without a slash at the end. Pumice adds a random port, which Microsoft ignores for `localhost`.
   * Set **Allow public client flows** to **Yes**. Signing in with a code needs it.
6. Do **not** create a client secret. A desktop program cannot keep one.
7. You will not find `XboxLive.signin` under *API permissions*. That is normal: Pumice asks for it during the sign-in.
8. From **Overview**, copy the **Application (client) ID** and the **Directory (tenant) ID**.

## 2. Try it once

Set the id as described in section 4 and sign in. Until Mojang approves the application, the Microsoft and Xbox steps succeed and the last one fails with:

> Mojang has not approved this build of Pumice yet, so Microsoft accounts cannot play with it

That message means that everything on your side is right.

## 3. Ask Mojang for approval

1. Have a public page that explains what Pumice is. The repository is enough if its README is clear.
2. Read the Minecraft EULA and Usage Guidelines. The form asks you to confirm it.
3. Fill in <https://aka.ms/mce-reviewappid>:

   | Field | Value |
   | --- | --- |
   | Contact email | The one of the Azure account. They compare them. |
   | Request type | New AppID for Approval |
   | Application name | `Pumice` |
   | Application (client) ID, Tenant ID | From section 1 |
   | Website | The public page |
   | Justification | Required. Requests without a good one are not reviewed. |

4. In the justification, describe what the launcher does and how it treats ownership. These statements are true for this code:
   * Players sign in with Microsoft in their own browser. Pumice never sees a password.
   * Ownership is checked with the Minecraft services before an account is added.
   * Offline accounts stay locked until a Microsoft account that owns the game was added on that installation. The check is in the core (`offline::check_allowed`), not only in the interface, and runs again on every start.
   * Tokens are encrypted on the player's computer and are only ever sent to Microsoft, Xbox Live and Mojang.
5. Requests are reviewed weekly. Sending the form twice does not help. Questions go to `enforce@minecraft.net`.

After the approval nothing changes in Pumice: the same id starts working.

## 4. Give Pumice the id

**In a build**, for everyone who downloads it. The variable is read when the program is compiled:

```sh
PUMICE_MSA_CLIENT_ID=00000000-0000-0000-0000-000000000000 cargo build --release
```

```powershell
$env:PUMICE_MSA_CLIENT_ID = "00000000-0000-0000-0000-000000000000"; cargo build --release
```

In GitHub Actions, save it as a repository *variable* (it is not a secret) and pass it to the build step:

```yaml
env:
  PUMICE_MSA_CLIENT_ID: ${{ vars.PUMICE_MSA_CLIENT_ID }}
```

**On one computer**, without compiling: set `modules.accounts.clientId` in the settings. It wins over the id of the build.

```sh
pumice call settings.update '{"patch":{"modules":{"accounts":{"clientId":"00000000-0000-0000-0000-000000000000"}}}}'
```

`accounts.status` tells which one is used. Accounts keep the id they signed in with, so changing it later does not sign anyone out.

Forks need an id of their own. Please do not reuse the one of the official builds.

## When something goes wrong

| Message | Cause |
| --- | --- |
| Microsoft does not accept this build of Pumice (AADSTS700016 or AADSTS700038) | The id is wrong, or the application was deleted. |
| ... (AADSTS50011) in the browser | The redirect URI is not exactly `http://localhost`. |
| ... (AADSTS7000218) | *Allow public client flows* is off, or the redirect URI was added under *Web*. |
| Mojang has not approved this build of Pumice yet | Section 3 is not finished. |
| The Microsoft client id is not valid | It is not a UUID. |

## How sign-ins are saved

* `accounts.bin` holds the tokens, encrypted with XChaCha20-Poly1305. The key is a single item called `dev.pumice.launcher` in the Windows Credential Manager, the macOS Keychain or the Linux Secret Service.
* `accounts.json` holds names, UUIDs and states. It never contains a token.
* Without a keychain, for example on a Linux server, sign-ins last until Pumice closes. To keep them there, set `PUMICE_SECRET_KEY` to 32 random bytes in hexadecimal (`openssl rand -hex 32`). Whoever has that value and `accounts.bin` can use the accounts, so treat it like a password.
