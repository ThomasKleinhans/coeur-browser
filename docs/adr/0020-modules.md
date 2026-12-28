# 0020 · Modules

A module is a part of Coeur that some people do without. **Settings > Modules** lists them all in one place: the ad blocker, on by default, the access for AI assistants, off by default, and the passwords, which the user adds.

## Decisions

1. **Off means nothing.** A module that is off has no process, thread, timer, network request or data in memory. Its buttons, menu entries, shortcuts and settings disappear. Only its line in **Settings > Modules** stays.
2. **Turning off keeps, removing erases.** The choices and data of a module wait for the next time. Erasing them is a separate button that asks first.
3. **Modules come with the program.** They share its updates, its review and its licence. Coeur downloads no code, and there is no store. This costs disk space for modules that are not used: about 0.8 MB for the passwords.
4. **The page says what a module costs**, next to its switch, with a measured figure.
5. **No common interface in the code.** Three modules that do different things share the page, the switch and the rule above. A plug-in system would add more code than it saves.

## Check

`qa/blocking-check.py` checks that nothing is blocked once the ad blocker is off, `qa/assistant-check.py` that nothing starts without the switch, and `qa/passwords-check.py` that the password module sends nothing before it is added and after it is turned off, and leaves pages alone.
