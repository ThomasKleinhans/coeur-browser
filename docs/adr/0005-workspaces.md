# 0005 · Native workspace shell

The sidebar, address toolbar and command palette are CEF Views. The dark
palette follows the supplied design's burgundy surfaces, compact navigation
and vertical workspace controls. Windows continues to provide the title bar
and window controls. The central panel hosts the active BrowserView. The
local demonstration page is served by the QA fixture.

A workspace owns tab membership and remembers its selected tab. Stable IDs
and per-workspace navigation let the shell reuse live views when moving
between workspaces. Inactive workspace tabs keep their metadata until
selected and use the same consent-based sleep policy as other background
tabs. Pinned tabs are ineligible for sleep. All workspaces share the same
CEF profile, cookies and site data.

The existing user-protected snapshot now includes workspace and tab
metadata, favourites, the last 160 distinct visited URLs and up to 32
recently closed tabs. Missing fields are supplied when loading older
snapshots. The native palette searches this local data. BrowserView
navigation still uses the existing HTTP and HTTPS URL validation.

The shell still presents one live foreground page. Split view requires
separate active view focus, resizing and eviction contracts. Split and peek
are deferred until those contracts can be validated with two actual pages.
