# 0003 · Resource management and tab hibernation

Adopted for v0.0.3. Waking is superseded by [0006](0006-wake-restoration.md), and the approval before automatic sleep by [0014](0014-automatic-sleep.md). Extend the [native CEF Views and session model](0002-tabs.md) with explicit tab sleep and Windows process-tree sampling.

## Lifecycle and user data

The ordered session remains independent of the CEF view registry. On startup the selected tab gets a view. Other restored tabs are metadata until selected. A background live view remains under Chromium's normal background scheduling. This implementation provides hibernation through closing the view and reloading the URL on selection. Freezing and script-based page inspection remain outside scope.

Sleep follows the normal CEF close handshake. Each pending request is associated with its tab ID, and the UI detaches the view after CEF reports readiness to close. The application keeps the tab's slot and metadata. Final browser closure releases the view held for retirement, after which the selected tab can create a new view. An unresolved unload decision can pause further automatic sleep, allowing memory to exceed the configured budget.

Closing a view can release private memory, depending on how much the remaining views share. Reopening requires a page load and reinitializes in-page state. The browser retains URL, title, tab order, selection, and user protection in its existing user-bound session snapshot on normal shutdown. Reading position, arbitrary page state, form edits, and back/forward history cannot be reconstructed by this session model. Sleep eligibility and reasons are runtime state.

## Eligibility and eviction

Automatic sleep requires a deliberate two-step approval for the selected page before it can become a candidate in the background. Navigation, observed activity, and reactivation clear approval. Manual sleep also requires confirmation, and moves selection to another tab before requesting close. Protected tabs, loading tabs, pages with observed interaction or active capture, and views with a page error are ineligible. Keyboard and pointer activity is recorded as a boolean per view. Playback without capture, asynchronous changes to a draft, and application-specific critical work can escape detection, so users approve sleep only when they can afford to reload the page.

The pure Rust policy picks the least recently active eligible tab. It records a reason in order of private commit threshold, live count threshold, and idle timeout. A per-view and background cooldown, at most one retirement at a time, and re-evaluation after closure limit repeated close/reload churn. The sampler must supply a usable reading to trigger memory-based sleep. Count and idle rules can still run when no usable reading is available. If there are no eligible views, all limits remain soft. See [settings and controls](../../README.md#tab-sleep-and-resource-use).

## Measurement

The browser process owns one worker that samples every two seconds while the figures are on screen, and less often otherwise, see [0019](0019-resting-cost.md). Windows process snapshots supply the descendant graph. Process handles and creation times help distinguish PID reuse and allow CPU accounting for observed descendants after exit. The UI reads the latest sample without waiting. An incomplete or stale reading is not shown as a complete measurement or used as a memory trigger.

The native resource row shows aggregate private committed memory for the browser and observed descendants. Private commit can include nonresident memory. CPU measures user plus kernel time across the tree per elapsed interval and can exceed 100% when several cores are in use. Neither counter assigns shared renderer, GPU, or utility costs to a tab. Processes that start and exit between snapshots can be missed. Dedicated GPU memory is outside these counters.

The separate benchmark runner measures fresh isolated profiles from first launch through readiness, a settled sample, and shutdown. It includes a private working set counter where Windows exposes it. It compares loaded runs before and after the change, then measures discard and restoration in the same workload. Managed and fully loaded runs differ in page residency and are reported separately. The managed Rust-only fixture measures restoration through fresh title and load readiness. The benchmark feature is opt-in and the staged production build uses the default feature set. [Reproduction commands](../../benchmarks/README.md)
