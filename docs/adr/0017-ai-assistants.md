# 0017 · Access for AI assistants

Assistants can already drive Chrome through an extension or a debugging port. The first needs a window, the second opens the whole profile to every program of the computer. Coeur offers them a browser of their own instead: no window, no port, and a person who is asked before anything that counts.

## How it works

1. **The assistant starts Coeur.** Its configuration names `coeur_browser.exe --assistant`, and both speak the Model Context Protocol over standard input and output. The versions from 2024-11-05 to 2026-07-28 are accepted.
2. **A small process waits.** It loads no page and takes about 7 MB and no processor time. The first use of a tool starts a second process, which has the pages.
3. **Pages without a window.** CEF draws them in memory at 1280 by 800, without the graphics card and without sound. The commands of Chromium's DevTools protocol pass inside the process. No debugging port is opened.
4. **It ends by itself.** Pages stop drawing after ten seconds and close after five minutes without use. When the assistant leaves, everything ends.

One page took about 140 MB here, all processes included, and no measurable processor time once loaded.

## What the assistant can do

Eleven tools: open an address, read, click, write, choose in a list, press a key, scroll, take a picture, move in the history, handle tabs and wait for a text. Reading gives the accessibility tree as text, where each control has a reference such as `e12`. It is much shorter than a picture. There is no tool to run a script, because a script would get around the questions below. Eight tabs at most.

## Protections

- **Off by default.** While the switch is off there is no process and no port, and a call only gets an explanation.
- **A key.** The setup holds a random key of 128 bits. Windows protects the copy that Coeur keeps. Both processes check it, the first one at each call. A new key in the settings shuts out every earlier setup.
- **A separate profile**, in `Assistants` inside the profile of the user. It is signed in nowhere. The settings erase it, and so does erasing all browsing data.
- **Questions to the user** before a password or a card is filled in, before signing in, paying, sending, deleting and downloading, and before an address of this computer or of the local network. They are asked in a Windows dialog that neither page nor assistant can answer. The buttons that accept wait for 1.2 seconds, the default is to refuse, and silence for 45 seconds refuses. An answer covers one action. Only sending can be allowed for a site, until the pages close.
- **A second look at the network.** After a click or a key, a request that sends or deletes something waits for the user too, whatever the button said.
- **Text of a page is marked as data**, not instructions. This helps an assistant and guarantees nothing, which is why the questions do not depend on it.
- **An icon near the clock** while pages are open, with **Stop it now**. The settings have the same button. After a stop, the assistant has to ask before it uses Coeur again.
- Permissions such as the camera and the location, the choice of files and links to other programs are refused. Ad blocking, the Chromium sandbox and certificate checks are those of the browser.

## Limits

- **Sensitive actions are recognized by words, by the kind of field and by requests.** A page can hide them: a link that deletes with a plain visit, an unusual word in a language that is not listed, or a WebSocket. Do not give an assistant a task whose mistakes you could not accept.
- What the assistant reads goes to the company that runs it.
- A program of the same Windows account can read the key in the configuration of the assistant. It could read the files of the user just as well.
- Nobody can sign in by hand in the profile of the assistants. That would need a window, and is left for later.
- Parts of a page that come from another site cannot be read, only seen in a picture.
- One assistant at a time. Another one is told to wait.
- An update of Coeur ends the idle process. The assistant has to connect again.
- The engine is the one of the browser, with the same missing security fixes.

## Tested

`qa/assistant-check.py` covers the points above with local pages, the sandbox of the renderers and the absence of ports included. Codex opened, filled in and sent a form by itself. Claude Code connected with the copied command, but was not asked to act. Claude Desktop and the ChatGPT app were not tried. Some versions of the latter on Windows are [reported](https://github.com/openai/codex/issues/38162) to find local tools without offering them in a chat.
