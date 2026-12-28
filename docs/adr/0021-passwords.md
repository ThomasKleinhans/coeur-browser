# 0021 · Passwords

An optional module fills in, saves and shares passwords. It is a small client for a [Bitwarden](https://bitwarden.com) account, written for Coeur.

## Decisions

1. **Bitwarden keeps the passwords.** It is open source, has apps for phones and other browsers, shares between accounts, imports from other managers, and can run on a server of one's own. Coeur does not have to run a service. Coeur is not made by Bitwarden and has no link with it.
2. **A client of our own.** The Bitwarden extension needs an extension system that Coeur lacks, and keeps a process in memory. The Bitwarden SDK is published under GPL-3.0 or a licence limited to Bitwarden products, which would bind the licence of Coeur. The client follows the published protocol and shares no code with other clients. The servers only accept the client types they know, so it signs in as a command line client, with the device name Coeur Browser. Its new libraries are under MIT or Apache-2.0.
3. **Windows does the cryptography and the network**, with CNG and WinHTTP. Only Argon2id, which Windows lacks, comes from a library. WinHTTP is loaded with the first request.
4. **The master password never leaves the PC** and is never stored. The server receives a hash, as with every client. `passwords.dat` holds the vault as the server encrypted it, and is protected again with DPAPI for the Windows user. The address, email and choices are in the session file.
5. **One job at a time, on a thread that ends with it.** The interface never waits for the network or the master password. Names and addresses are read when the vault opens; a password only when it is used.
6. **It locks** after an hour without use of Coeur, or 5 or 15 minutes, or only when Coeur closes. Locking drops the keys. No resident timer is added: the regular check of the tabs does it.
7. **Forms are read only when the page changes or is used**, by a script in the main frame that answers with a number. It leaves the page nothing to call. The browser process checks the site again before it sends a password, and the page process before it fills it in.
8. **Coeur fills in by itself only when there is no doubt:** exactly one login for this very host, a secure page, an empty form, a normal tab, and no request for the master password on that item. Otherwise the user picks a login behind the key in the top bar. A saved address on the same registered domain is proposed there too.
9. **Saving is offered once the form is gone**, which means that the site has most likely accepted the password. The save sends every field that Coeur does not show back unchanged, and is refused if the item changed elsewhere.
10. **A copied password leaves the clipboard after 30 seconds**, and is kept out of the history of the Windows clipboard.
11. **AI assistants never see it.** They work in another profile, without modules.

## Results

Median of three runs with `qa/passwords-check.py --memory`, one simple page and 303 items, 12 seconds after the start. Memory is the private memory of the process, in MiB.

| Module | Browser process | All processes | Threads |
|---|---|---|---|
| Absent | 45.6 | 185.8 | 53 |
| Locked | 46.1 | 190.0 | 53 |
| Unlocked | 48.3 | 192.4 | 54 |

The module itself lives in the browser process only: about 3 MiB when unlocked. The other processes vary by a few MiB between runs and profiles. The processor stayed under 2% of one core in all three states, without a difference that can be told from chance.

## Limits

- Not checked against the official servers or Vaultwarden, only against a test server written from the protocol. A difference would show as a refused sign-in or save.
- Filling in without a click has a cost: a script that got into a site can read the password of that site. **Fill in sign-in forms** turns it off, and the key in the top bar still works.
- Passwords in memory can be read by programs of the same Windows user while the vault is unlocked. Keys and passwords are cleared after use, but the interface and Chromium keep copies of the fields for a while.
- Forms inside frames of other sites are not filled in.
- Codes for two-step sign-in, passkeys and files are kept in Bitwarden but not shown. Only logins can be changed in Coeur; cards, identities and notes can be read.
- To sign in to the account: a code from an app, by email or from a YubiKey. Security keys (WebAuthn) and Duo are not supported.
- Items in formats newer than this version are counted, not shown, and never changed.
- Without a connection the vault opens with its last copy, but nothing can be saved.
- Sharing uses the organizations of Bitwarden, created on its website. A shared item belongs to the organization, and Coeur cannot take it back.
