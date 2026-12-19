//! CEF owns these handlers. Only copied values leave the UI-thread callbacks,
//! so queued events never retain a browser, a frame or a borrowed CEF string.
use crate::{
    core::{Id, safe_url},
    ui::event,
};
use cef::*;

pub enum Event {
    Address(String),
    Title(String),
    Loading(bool, bool, bool),
    Error(String),
    Popup(String),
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
        fn life_span_handler(&self) -> Option<LifeSpanHandler> { Some(Lifetime::new(self.id)) }
        fn display_handler(&self) -> Option<DisplayHandler> { Some(Display::new(self.id)) }
        fn load_handler(&self) -> Option<LoadHandler> { Some(Load::new(self.id)) }
        fn request_handler(&self) -> Option<RequestHandler> { Some(Navigation::new(self.id)) }
        fn download_handler(&self) -> Option<DownloadHandler> { Some(Downloads::new(self.id)) }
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
        event(id, Event::Error("Pop-up blocked".into()));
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
            event(self.id, Event::Closed);
        }
    }
}

wrap_request_handler! {
    struct Navigation { id: Id }
    impl RequestHandler {
        fn on_before_browse(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            request: Option<&mut Request>, _gesture: i32, _redirect: i32,
        ) -> i32 {
            if frame.is_some_and(|f| f.is_main() == 0)
                || request.is_some_and(|r| safe_url(&CefString::from(&r.url()).to_string()))
            {
                return 0;
            }
            event(self.id, Event::Error("Navigation blocked".into()));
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
    }
}

wrap_load_handler! {
    struct Load { id: Id }
    impl LoadHandler {
        fn on_loading_state_change(
            &self, _browser: Option<&mut Browser>, loading: i32, back: i32, forward: i32,
        ) {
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
                event(self.id, Event::Error(format!("Page failed to load ({code:?})")));
            }
        }
    }
}

wrap_download_handler! {
    struct Downloads { id: Id }
    impl DownloadHandler {
        fn can_download(
            &self, _browser: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>,
        ) -> i32 {
            event(self.id, Event::Error("Downloads are disabled".into()));
            0
        }

        fn on_before_download(
            &self, _browser: Option<&mut Browser>, _item: Option<&mut DownloadItem>,
            _name: Option<&CefString>, _callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            // Claim the download without retaining or executing the continuation.
            event(self.id, Event::Error("Downloads are disabled".into()));
            1
        }
    }
}
