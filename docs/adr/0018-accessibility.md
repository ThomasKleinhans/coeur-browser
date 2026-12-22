# 0018 · Accessibility

The interface is made of native CEF views, so Windows already gives screen readers its buttons and fields. This decision covers what was missing: names that say enough, news of what appears, and a way around the window without a mouse.

## Decisions

1. **Every control has a name of its own.** Two buttons that both said "Close" or "Remove" now add what they act on. The selected tab, workspace and settings section say "selected" in their name, because CEF has no way to give a button a state.
2. **What appears is announced.** Opening a panel moves the keyboard into it, but a panel has no name in CEF. Its text is sent as a UI Automation notification, except when a field takes the keyboard, since the field already says its name. Permission questions, short messages, the position in a search and the suggestion chosen with the arrows are announced too. These do not move the keyboard.
3. **F6 and Shift+F6** go around the page, the small panels above it, the address bar and the tabs. Tab continues from there.
4. **Nothing runs without a listener.** Windows loads its accessibility library in Coeur when a program reads the interface. Coeur looks for it and never loads it, so the processes stay as they were. Narrator does not set the system flag of screen readers, which is why the flag is not used.

CEF does not give access to the accessibility object of its views. The notification comes from a small object of Coeur that only names the window.

The contrast of text is at least 4.5 to 1 in both themes, which a unit test checks for each colour of a workspace.

## Limits

- CEF has no role for a panel, a list, a heading or a switch. Panels are announced as text, and a switch is a button whose name gives its state.
- Text and pictures of the panels are disabled buttons for Windows. A screen reader that explores the window item by item says "button, unavailable" after them.
- The contrast themes of Windows do not change the interface of Coeur. Web pages follow them as in Chromium.
- The text of the interface follows the scale of the display, not the separate text size of Windows.
- Checked through UI Automation, not yet by ear with Narrator, NVDA or JAWS.
