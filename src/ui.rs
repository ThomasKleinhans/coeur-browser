use std::cell::Cell;

use cef::*;

wrap_life_span_handler! {
    struct BrowserLifetime {
        open_browsers: Cell<usize>,
    }

    impl LifeSpanHandler {
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: i32,
            _target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: i32,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut i32>,
        ) -> i32 {
            // The prototype has one content view. Never create page-requested
            // auxiliary windows or replace the active navigation.
            1
        }

        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            self.open_browsers.set(self.open_browsers.get().saturating_add(1));
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            let remaining = self.open_browsers.get().saturating_sub(1);
            self.open_browsers.set(remaining);
            if remaining == 0 {
                quit_message_loop();
            }
        }
    }
}

wrap_client! {
    struct BrowserClient {
        lifetime: LifeSpanHandler,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.lifetime.clone())
        }
    }
}

wrap_browser_view_delegate! {
    struct ChromeView {}

    impl ViewDelegate {}

    impl BrowserViewDelegate {
        fn browser_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }

        fn chrome_toolbar_type(&self, _browser_view: Option<&mut BrowserView>) -> ChromeToolbarType {
            ChromeToolbarType::NORMAL
        }
    }
}

wrap_window_delegate! {
    struct BrowserWindow {
        browser_view: BrowserView,
    }

    impl ViewDelegate {
        fn preferred_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 1100, height: 760 }
        }

        fn minimum_size(&self, _view: Option<&mut View>) -> Size {
            Size { width: 480, height: 320 }
        }
    }

    impl PanelDelegate {}

    impl WindowDelegate {
        fn window_runtime_style(&self) -> RuntimeStyle {
            RuntimeStyle::CHROME
        }

        fn can_resize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_maximize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn can_minimize(&self, _window: Option<&mut Window>) -> i32 {
            1
        }

        fn on_window_created(&self, window: Option<&mut Window>) {
            if let Some(window) = window {
                let mut view = View::from(&self.browser_view);
                // Attaching the view creates the browser and initializes the
                // Chrome toolbar for this window.
                let settings = BoxLayoutSettings { cross_axis_alignment: AxisAlignment::STRETCH, ..Default::default() };
                if let Some(layout) = window.set_to_box_layout(Some(&settings)) {
                    window.add_child_view(Some(&mut view));
                    layout.set_flex_for_view(Some(&mut view), 1);
                    if let Some(mut toolbar) = self.browser_view.chrome_toolbar() {
                        window.add_child_view_at(Some(&mut toolbar), 0);
                        toolbar.set_visible(1);
                    }
                    window.layout();
                }
            }
        }

        fn can_close(&self, _window: Option<&mut Window>) -> i32 {
            if let Some(host) = self.browser_view.browser().and_then(|browser| browser.host()) {
                return host.try_close_browser();
            }
            1
        }
    }
}

/// Creates the prototype window on the CEF UI thread after initialization.
pub(super) fn open(url: &str) -> bool {
    let mut client = BrowserClient::new(BrowserLifetime::new(Cell::new(0)));
    let mut view_delegate = ChromeView::new();
    let Some(browser_view) = browser_view_create(
        Some(&mut client),
        Some(&CefString::from(url)),
        Some(&BrowserSettings::default()),
        None,
        None,
        Some(&mut view_delegate),
    ) else {
        return false;
    };

    let mut window_delegate = BrowserWindow::new(browser_view.clone());
    let Some(window) = window_create_top_level(Some(&mut window_delegate)) else {
        return false;
    };

    if browser_view.browser().is_none() {
        window.close();
        return false;
    }

    // Never present a browsing surface without trusted address controls.
    if window.child_view_count() != 2
        || !browser_view
            .chrome_toolbar()
            .is_some_and(|bar| bar.is_visible() != 0 && bar.bounds().height > 0)
    {
        window.close();
        // Browser creation succeeded. Pump through OnBeforeClose even on failure.
        run_message_loop();
        return false;
    }
    window.set_title(Some(&CefString::from("Rust Browser")));
    browser_view.set_prefer_accelerators(1);
    window.show();
    View::from(&browser_view).request_focus();
    true
}
