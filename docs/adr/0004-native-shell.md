# 0004 · Native shell and design tokens

v0.0.4 keeps the windowed CEF Views runtime. A horizontal native layout
holds a paged vertical tab rail and a content column. The column holds an
address toolbar, a settings panel, a flexed Chromium view and resource
controls. Native buttons and text fields preserve focus handling and
platform accessibility roles. Seven reusable tab buttons bound shell cost
as session size grows. Cached visible tab state avoids rewriting unchanged
labels during browser callbacks. No additional event loop, runtime or
animation timer was introduced.

Spacing, tab dimensions, typography, and light and dark color palettes
live in `src/controls/design.rs`. Session storage keeps the explicit shell
theme with Light as the fallback for older sessions. The themes apply to
native chrome. Chromium and the OS remain responsible for their own UI.

The address indicator describes the address scheme, with a neutral
loading state. It makes no certificate claim. The existing navigation
validation, sandbox, data-loss checks and CEF close handshake remain in
force. The browser views now attach to the content panel on the CEF UI
thread. Teardown detaches each view from that same panel after CEF authorizes
the close.

The palette uses CEF's native window theme-color API. [CEF window interface](https://github.com/chromiumembedded/cef/blob/master/include/views/cef_window.h)
