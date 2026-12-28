//! CEF owns these handlers. Only copied values leave the UI-thread callbacks,
//! so queued events never retain a browser, a frame or a borrowed CEF string.
use crate::{
    core::{Download, Failure, FailureKind, Id, Permission, safe_url},
    ui::event,
};
use cef::*;

pub(crate) mod blocking;
mod downloads;
mod forms;
mod icons;
mod page_check;
mod permissions;
mod quiet;
pub mod updates;
use blocking::Filter;
pub use blocking::{blocked_count, load_rules, rules_ready, set_blocking};
use downloads::Transfers;
pub use downloads::cancel_download;
pub use forms::{Form, fill as fill_login, fill_details, look as look_for_login};
pub use icons::{Pixels, decode_icon, download_icon, ranked as ranked_icons};
pub use page_check::{Verdict, ask_frames, child_app};
use permissions::Permissions;
pub use permissions::{answer, forget_site};
pub use quiet::{app, app_without_window, set_preferences};

pub enum Event {
    /// Input in the page. True when it may have added text.
    Interaction(bool),
    /// A new main document replaced the previous one.
    Document,
    /// DevTools message ID and scroll offset in CSS pixels.
    Position(i32, Option<[i32; 2]>),
    Capture(bool),
    /// The page started to make sound.
    Audible,
    /// Token of the question and answer of one frame before sleep.
    Checked(i32, Verdict),
    Address(String),
    Title(String),
    /// Addresses of the icons of the page.
    Icons(Vec<String>),
    /// An icon asked for a page, as PNG. None when it cannot be used.
    Icon {
        page: String,
        address: String,
        png: Option<Vec<u8>>,
    },
    Loading(bool, bool, bool),
    /// Something was refused. The page itself is fine.
    Notice(String),
    Failed(Failure),
    /// Matches of the search in the page, the current one, and whether the
    /// count is final.
    Found(i32, i32, bool),
    Popup(String),
    Download(Download),
    Permission {
        request: u64,
        origin: String,
        /// The page asks for itself, not an embedded frame.
        own: bool,
        wanted: Vec<Permission>,
    },
    PermissionGone,
    /// What the page has to sign in with.
    Form(Form),
    /// Whether a frame took something of a card or of an address.
    Details(bool),
    /// A login the user has just sent, or only its name.
    Login {
        url: String,
        name: String,
        password: crate::vault::Secret,
    },
    Crashed,
    Ready,
    Closed,
}

pub fn client(id: Id) -> Client {
    TabClient::new(id)
}

wrap_client! {
    struct TabClient { id: Id }
    impl Client {
        fn input_handler(&self) -> Option<InputHandler> { Some(Activity::new(self.id)) }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(Lifetime::new(self.id)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Display::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Load::new(self.id)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Navigation::new(self.id)) }
        fn permission_handler(&self) -> Option<PermissionHandler> { Some(Permissions::new(self.id)) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(Transfers::new(self.id)) }
        fn focus_handler(&self) -> Option<FocusHandler> { Some(Focus::new()) }
        fn find_handler(&self) -> Option<FindHandler> { Some(Finder::new(self.id)) }
        fn audio_handler(&self) -> Option<AudioHandler> { Some(Sound::new(self.id)) }
        fn context_menu_handler(&self) -> Option<ContextMenuHandler> { Some(PageMenu::new(self.id)) }
        fn drag_handler(&self) -> Option<DragHandler> { Some(Dropped::new(self.id)) }

        fn on_process_message_received(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            source: ProcessId, message: Option<&mut ProcessMessage>,
        ) -> i32 {
            let mut message = message;
            let answer = page_check::answered(message.as_deref_mut())
                .or_else(|| forms::answered(frame, message));
            match answer.filter(|_| source == ProcessId::RENDERER) {
                Some(answer) => {
                    event(self.id, answer);
                    1
                }
                None => 0,
            }
        }
    }
}

wrap_audio_handler! {
    struct Sound { id: Id }
    impl AudioHandler {
        // CEF asks when a page becomes audible. Refusing the capture leaves the
        // sound alone, and the question is the only sign that it plays.
        fn audio_parameters(
            &self, _browser: Option<&mut Browser>, _params: Option<&mut AudioParameters>,
        ) -> i32 {
            event(self.id, Event::Audible);
            0
        }
    }
}

// Text can also arrive without a key: pasted from the menu, or dropped.
wrap_context_menu_handler! {
    struct PageMenu { id: Id }
    impl ContextMenuHandler {
        fn on_context_menu_command(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>, command: i32, _flags: EventFlags,
        ) -> i32 {
            let paste = [sys::cef_menu_id_t::MENU_ID_PASTE, sys::cef_menu_id_t::MENU_ID_PASTE_MATCH_STYLE];
            if paste.iter().any(|id| *id as i32 == command) {
                event(self.id, Event::Interaction(true));
            }
            0
        }
    }
}

wrap_drag_handler! {
    struct Dropped { id: Id }
    impl DragHandler {
        fn on_drag_enter(
            &self, _browser: Option<&mut Browser>, _data: Option<&mut DragData>,
            _mask: DragOperationsMask,
        ) -> i32 {
            event(self.id, Event::Interaction(true));
            0
        }
    }
}

// UI-thread observations only. Never copy text, key codes, coordinates or
// native event handles. Every callback leaves Chromium's input routing intact.
wrap_input_handler! {
    struct Activity { id: Id }
    impl InputHandler {
        fn on_pre_keyboard_event(
            &self, _browser: Option<&mut Browser>, input: Option<&KeyboardInputEvent>,
            context: Option<&InputEventContext>, _shortcut: Option<&mut i32>,
        ) -> i32 {
            let field = context.is_none_or(|ctx| ctx.focus_on_editable_field != 0);
            // Outside a field, the space bar scrolls. Other keys may be a game's.
            const SPACE: i32 = 0x20;
            if input.is_some_and(|key| match key.type_ {
                KeyEventType::KEYUP => false,
                KeyEventType::CHAR => field || key.windows_key_code != SPACE,
                _ => field,
            }) {
                event(self.id, Event::Interaction(true));
            }
            0
        }

        fn on_pre_mouse_event(
            &self, _browser: Option<&mut Browser>, input: Option<&MouseInputEvent>,
        ) -> i32 {
            if input.is_some_and(|mouse| mouse.type_ == MouseInputEventType::DOWN) {
                event(self.id, Event::Interaction(false));
            }
            0
        }

        fn on_pre_gesture_event(
            &self, _browser: Option<&mut Browser>, input: Option<&GestureInputEvent>,
        ) -> i32 {
            if input.is_some_and(|gesture| matches!(gesture.type_,
                GestureInputEventType::TAP_DOWN | GestureInputEventType::TAP
                | GestureInputEventType::LONG_PRESS | GestureInputEventType::DOUBLE_TAP)) {
                event(self.id, Event::Interaction(false));
            }
            0
        }
    }
}

fn popup(id: Id, target: Option<&CefString>, disposition: WindowOpenDisposition, gesture: i32) {
    // CEF can omit the target name for _blank. Accept only tab dispositions.
    // Always cancel the actual popup to prevent a scriptable opener relationship.
    if gesture != 0
        && matches!(
            disposition,
            WindowOpenDisposition::NEW_FOREGROUND_TAB | WindowOpenDisposition::NEW_BACKGROUND_TAB
        )
        && let Some(url) = target.map(ToString::to_string)
        && (url.starts_with("https://") || url.starts_with("http://"))
        && safe_url(&url)
    {
        event(id, Event::Popup(url));
    } else {
        event(id, Event::Notice("Pop-up blocked".into()));
    }
}

wrap_life_span_handler! {
    struct Lifetime { id: Id }
    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            target: Option<&CefString>,
            name: Option<&CefString>,
            disposition: WindowOpenDisposition,
            gesture: i32,
            _features: Option<&PopupFeatures>,
            _window: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra: Option<&mut Option<DictionaryValue>>,
            _no_js_access: Option<&mut i32>,
        ) -> i32 {
            let name = name.map(ToString::to_string).unwrap_or_default();
            let blank = name.is_empty() || name.eq_ignore_ascii_case("_blank");
            popup(self.id, target, disposition, if blank { gesture } else { 0 });
            1
        }

        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            // Alloy has finished beforeunload. The UI detaches this view
            // asynchronously instead of forwarding close to the entire window.
            event(self.id, Event::Ready);
            1
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            downloads::browser_closed(self.id);
            blocking::page_closed(self.id);
            event(self.id, Event::Closed);
        }
    }
}

wrap_request_handler! {
    struct Navigation { id: Id }
    impl RequestHandler {
        // CEF IO thread. Downloads and page addresses are the user's choice.
        fn resource_request_handler(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            _request: Option<&mut Request>, _navigation: i32, download: i32,
            _initiator: Option<&CefString>, _disable: Option<&mut i32>,
        ) -> Option<ResourceRequestHandler> {
            (download == 0).then(|| Filter::new(self.id))
        }

        fn on_before_browse(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            request: Option<&mut Request>, _gesture: i32, _redirect: i32,
        ) -> i32 {
            if request.as_ref().is_none_or(|r| CefString::from(&r.method()).to_string() != "GET") {
                event(self.id, Event::Interaction(true));
            }
            if frame.is_some_and(|f| f.is_main() == 0) {
                return 0;
            }
            let url = request.map(|r| CefString::from(&r.url()).to_string()).unwrap_or_default();
            if safe_url(&url) {
                blocking::page_changed(self.id, url);
                return 0;
            }
            event(self.id, Event::Notice("Coeur opens HTTP and HTTPS addresses only".into()));
            1
        }

        fn on_open_urlfrom_tab(
            &self, _browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            target: Option<&CefString>, disposition: WindowOpenDisposition, gesture: i32,
        ) -> i32 {
            if disposition == WindowOpenDisposition::CURRENT_TAB {
                // OnBeforeBrowse checks the actual destination, including redirects.
                return 0;
            }
            popup(self.id, target, disposition, gesture);
            1
        }

        fn on_render_process_terminated(
            &self, _browser: Option<&mut Browser>, _status: TerminationStatus,
            _code: i32, _description: Option<&CefString>,
        ) {
            event(self.id, Event::Crashed);
        }
    }
}

wrap_display_handler! {
    struct Display { id: Id }
    impl DisplayHandler {
        // Source access is observable. Playback without capture is not.
        fn on_media_access_change(&self, _browser: Option<&mut Browser>, video: i32, audio: i32) {
            event(self.id, Event::Capture(video != 0 || audio != 0));
        }

        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: i32) {
            if fullscreen != 0 {
                event(self.id, Event::Interaction(false));
            }
        }

        fn on_address_change(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, url: Option<&CefString>,
        ) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                event(self.id, Event::Address(url.map(ToString::to_string).unwrap_or_default()));
            }
        }

        fn on_title_change(&self, _browser: Option<&mut Browser>, title: Option<&CefString>) {
            event(self.id, Event::Title(title.map(ToString::to_string).unwrap_or_default()));
        }

        fn on_favicon_urlchange(
            &self, _browser: Option<&mut Browser>, urls: Option<&mut CefStringList>,
        ) {
            if let Some(urls) = urls {
                event(self.id, Event::Icons(icons::addresses(urls)));
            }
        }
    }
}

wrap_load_handler! {
    struct Load { id: Id }
    impl LoadHandler {
        fn on_load_start(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>, _kind: TransitionType,
        ) {
            if frame.is_some_and(|f| f.is_main() != 0) {
                event(self.id, Event::Document);
            }
        }

        fn on_loading_state_change(
            &self, browser: Option<&mut Browser>, loading: i32, back: i32, forward: i32,
        ) {
            if loading == 0 && let Some(frame) = browser.and_then(|b| b.main_frame()) {
                blocking::page_settled(self.id, CefString::from(&frame.url()).to_string());
            }
            event(self.id, Event::Loading(loading != 0, back != 0, forward != 0));
        }

        fn on_load_error(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            code: Errorcode, _text: Option<&CefString>, failed_url: Option<&CefString>,
        ) {
            // Stopping a load or replacing it with a new navigation is normal.
            if code != Errorcode::ABORTED && frame.is_some_and(|f| f.is_main() != 0) {
                // A failed navigation can commit a Chromium error page with
                // an internal URL. Show the attempted web address instead.
                if let Some(url) = failed_url.map(ToString::to_string).filter(|url| safe_url(url)) {
                    event(self.id, Event::Address(url));
                }
                event(self.id, Event::Failed(load_error(code)));
            }
        }
    }
}

thread_local! { static KEYBOARD_HELD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Keeps the keyboard away from the pages while a panel is open. A new page
/// asks for it as soon as Chromium has created it.
pub fn hold_keyboard(held: bool) {
    KEYBOARD_HELD.set(held);
}

// A page that loads must not take the keyboard from the field being typed in.
// The shell gives it to the page when a navigation is asked for.
wrap_focus_handler! {
    struct Focus {}
    impl FocusHandler {
        fn on_got_focus(&self, _browser: Option<&mut Browser>) {
                if KEYBOARD_HELD.get() {
                    crate::ui::command(crate::core::Command::KeepKeyboard);
                }
            }
        fn on_set_focus(&self, _browser: Option<&mut Browser>, source: FocusSource) -> i32 {
            {
                i32::from(source == FocusSource::NAVIGATION || KEYBOARD_HELD.get())
            }
        }
    }
}

wrap_find_handler! {
    struct Finder { id: Id }
    impl FindHandler {
        fn on_find_result(
            &self, _browser: Option<&mut Browser>, _identifier: i32, count: i32,
            _selection: Option<&Rect>, active: i32, last: i32,
        ) {
            event(self.id, Event::Found(count, active, last != 0));
        }
    }
}

pub fn position_observer(id: Id) -> DevToolsMessageObserver {
    PositionObserver::new(id)
}

// Reads two numbers from one layout reply. Nothing else is copied or kept.
wrap_dev_tools_message_observer! {
    struct PositionObserver { id: Id }
    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self, _browser: Option<&mut Browser>, message: i32, success: i32, result: Option<&[u8]>,
        ) {
            let position = result.filter(|_| success != 0).and_then(scroll_offset);
            event(self.id, Event::Position(message, position));
        }
    }
}

fn scroll_offset(reply: &[u8]) -> Option<[i32; 2]> {
    let reply: serde_json::Value = serde_json::from_slice(reply).ok()?;
    let viewport = reply.get("cssLayoutViewport")?;
    let read = |key| Some(viewport.get(key)?.as_f64()?.clamp(0.0, i32::MAX as f64) as i32);
    Some([read("pageX")?, read("pageY")?])
}

/// Storage for private tabs. Without a path Chromium keeps it in memory, apart
/// from the normal profile, and drops it with the last page that uses it.
pub fn private_context() -> Option<RequestContext> {
    let settings = RequestContextSettings {
        size: size_of::<sys::cef_request_context_settings_t>(),
        ..Default::default()
    };
    request_context_create_context(Some(&settings), None).filter(|context| {
        CefString::from(&context.cache_path())
            .to_string()
            .is_empty()
    })
}

wrap_completion_callback! {
    struct Finished {}
    impl CompletionCallback {}
}

/// Cookies, sign-ins and the network cache go now. Other site storage is on
/// disk only and goes with the profile folder, see `storage::erase_pending`.
pub fn erase_network_data() {
    if let Some(cookies) = cookie_manager_get_global_manager(None) {
        cookies.delete_cookies(None, None, None);
        cookies.flush_store(None);
    }
    if let Some(context) = request_context_get_global_context() {
        // This CEF version crashes when these calls get no callback.
        context.clear_http_cache(Some(&mut Finished::new()));
        context.clear_http_auth_credentials(Some(&mut Finished::new()));
        context.clear_certificate_exceptions(None);
    }
}

/// Sends Chromium the signal it reacts to when the computer runs short of
/// memory, at its lower level. Pages keep their state.
pub fn release_caches(host: &BrowserHost) {
    if let Some(mut parameters) = dictionary_value_create() {
        parameters.set_string(Some(&"level".into()), Some(&"moderate".into()));
        host.execute_dev_tools_method(
            0,
            Some(&"Memory.simulatePressureNotification".into()),
            Some(&mut parameters),
        );
    }
}

fn load_error(code: Errorcode) -> Failure {
    let kind = match code {
        Errorcode::NAME_NOT_RESOLVED => FailureKind::NotFound,
        Errorcode::INTERNET_DISCONNECTED => FailureKind::Offline,
        Errorcode::CONNECTION_REFUSED => FailureKind::Refused,
        Errorcode::TIMED_OUT | Errorcode::CONNECTION_TIMED_OUT | Errorcode::DNS_TIMED_OUT => {
            FailureKind::Slow
        }
        // Chromium numbers certificate problems from -200 to -299.
        _ if (-299..=-200).contains(&(sys::cef_errorcode_t::from(code) as i32)) => {
            FailureKind::Insecure
        }
        _ => FailureKind::Other,
    };
    Failure {
        kind,
        code: format!("{:?}", sys::cef_errorcode_t::from(code)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_errors_name_their_cause_and_keep_the_code() {
        let kind = |code| load_error(code).kind;
        assert_eq!(kind(Errorcode::NAME_NOT_RESOLVED), FailureKind::NotFound);
        for code in [
            Errorcode::CERT_AUTHORITY_INVALID,
            Errorcode::CERT_REVOKED,
            Errorcode::CERT_WEAK_KEY,
        ] {
            assert_eq!(kind(code), FailureKind::Insecure);
        }
        let other = load_error(Errorcode::EMPTY_RESPONSE);
        assert_eq!(other.kind, FailureKind::Other);
        assert_eq!(other.code, "ERR_EMPTY_RESPONSE");
    }

    #[test]
    fn scroll_offset_accepts_only_a_complete_layout_reply() {
        let reply = br#"{"cssLayoutViewport":{"pageX":0,"pageY":1200.6,"clientWidth":800}}"#;
        assert_eq!(scroll_offset(reply), Some([0, 1200]));
        let negative = br#"{"cssLayoutViewport":{"pageX":-4,"pageY":1e300}}"#;
        assert_eq!(scroll_offset(negative), Some([0, i32::MAX]));
        for bad in [
            &b"{}"[..],
            b"",
            br#"{"cssLayoutViewport":{"pageX":"1","pageY":2}}"#,
        ] {
            assert_eq!(scroll_offset(bad), None);
        }
    }
}
