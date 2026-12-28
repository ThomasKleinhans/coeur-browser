# 0022 · Site icons and favourite pages

Tabs, favourites, history and suggestions show the icon of each site. A favourite of the sidebar has a page of its own, shared by the workspaces.

## Site icons

1. **Only pages that are open bring icons.** A page announces its icon and Chromium downloads it, without cookies. Coeur never asks a site for the icon of a favourite that is not open: it would tell the site, and cost a request, without a visit.
2. **The page process decodes the image**, inside the sandbox. The browser process gets a bitmap, reduces it to 32 pixels and keeps it as a small PNG.
3. **Icons belong to a host.** Its pages share them, up to four, because some sites have one for each service. There are 512 at most, of 6 KB at most. An icon is asked for again after a week. A page can try four addresses, since some animate their icon.
4. **They are drawn only for the rows on screen**, like the letters before. An icon that would vanish on the background gets a plate behind it.
5. **`icons.dat` is separate from the session** and protected with DPAPI. A damaged file only costs the icons. Icons of sites that are in no tab, favourite or history entry are dropped, also when the history is erased.
6. **Private tabs neither take nor show icons.**

## Favourite pages

1. **One page for each sidebar favourite**, opened by the first click. It is a tab that belongs to no workspace: it is left out of the list, and appears in the workspace where it was called.
2. **It stays loaded.** Automatic sleep leaves it alone. There are four at most, and they are not loaded at startup, which would cost memory for pages that may not be used.
3. **It is left as it was**, also when it went to another address. Closing it unloads it. The next click opens the address of the favourite.
4. **Leaving the sidebar turns the page into a tab** of the workspace it was last shown in, so that nothing is lost.
5. **Other favourites open in a tab**, as before. Without a tile their page could not be found again.

## Clicks beside the address bar

The panel of the address bar no longer has a layer that swallows the first click. While it is open, a hook on the messages of the window's own thread tells when a button goes down beside it. The click goes on to its target unchanged. Other panels still take the click that closes them.

## Limits

- Favourites that were imported, or saved before this version, show a letter until their site is visited.
- Four favourites with heavy pages can hold more memory than the limit of automatic sleep. Closing them, or **Put to sleep** in their menu, frees it.
