//! Permission requests wait here for the user's answer. Nothing is granted
//! without one, and a request that loses its page is refused.
use super::*;
use crate::core::{Answer, Permission};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

enum Reply {
    Prompt(u64, PermissionPromptCallback),
    Media(u32, MediaAccessCallback),
}

struct Pending {
    tab: Id,
    reply: Reply,
}

// CEF UI thread only.
thread_local! {
    static WAITING: RefCell<HashMap<u64, Pending>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

pub fn answer(request: u64, answer: Answer) {
    // Continuing can start another request. Release the map first.
    let Some(pending) = WAITING.with_borrow_mut(|w| w.remove(&request)) else {
        return;
    };
    match pending.reply {
        Reply::Prompt(_, callback) => callback.cont(match answer {
            Answer::Allow => PermissionRequestResult::ACCEPT,
            Answer::Block => PermissionRequestResult::DENY,
            Answer::Dismiss => PermissionRequestResult::DISMISS,
        }),
        Reply::Media(wanted, callback) if answer == Answer::Allow => callback.cont(wanted),
        Reply::Media(_, callback) => callback.cancel(),
    }
}

/// Returns the pages' own requests to Chromium's "ask" state.
pub fn forget_site(origin: &str) {
    let Some(context) = request_context_get_global_context() else {
        return;
    };
    let origin = CefString::from(origin);
    for kind in [
        ContentSettingTypes::GEOLOCATION,
        ContentSettingTypes::NOTIFICATIONS,
        ContentSettingTypes::CLIPBOARD_READ_WRITE,
        ContentSettingTypes::MEDIASTREAM_CAMERA,
        ContentSettingTypes::MEDIASTREAM_MIC,
    ] {
        context.set_content_setting(
            Some(&origin),
            Some(&origin),
            kind,
            ContentSettingValues::DEFAULT,
        );
    }
}

fn wait(tab: Id, reply: Reply) -> Option<u64> {
    WAITING.with_borrow_mut(|waiting| {
        if waiting.values().any(|p| p.tab == tab) {
            return None;
        }
        let request = NEXT.replace(NEXT.get() + 1);
        waiting.insert(request, Pending { tab, reply });
        Some(request)
    })
}

fn known(flags: u32, table: &[(u32, Permission)]) -> Option<Vec<Permission>> {
    let covered = table.iter().fold(0, |all, (flag, _)| all | flag);
    (flags != 0 && flags & !covered == 0).then(|| {
        table
            .iter()
            .filter(|(flag, _)| flags & flag != 0)
            .map(|(_, permission)| *permission)
            .collect()
    })
}

/// The origin asking and whether it is also the page's own origin.
fn asker(browser: Option<&mut Browser>, origin: Option<&CefString>) -> Option<(String, bool)> {
    let origin = crate::core::origin(&origin?.to_string())?;
    let page = browser?.main_frame()?;
    let page = crate::core::origin(&CefString::from(&page.url()).to_string());
    let own = page.as_ref() == Some(&origin);
    Some((origin, own))
}

wrap_permission_handler! {
    pub struct Permissions { id: Id }
    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self, browser: Option<&mut Browser>, _frame: Option<&mut Frame>,
            origin: Option<&CefString>, requested: u32, callback: Option<&mut MediaAccessCallback>,
        ) -> i32 {
            // Returning 0 refuses. Screen and system audio capture always end here.
            let table = [(2, Permission::Camera), (1, Permission::Microphone)];
            let Some(wanted) = known(requested, &table) else {
                event(self.id, Event::Notice("Screen capture is not available. The request was refused.".into()));
                return 0;
            };
            let (Some((origin, own)), Some(callback)) = (asker(browser, origin), callback) else { return 0 };
            let Some(request) = wait(self.id, Reply::Media(requested, callback.clone())) else { return 0 };
            event(self.id, Event::Permission { request, origin, own, wanted });
            1
        }

        fn on_show_permission_prompt(
            &self, browser: Option<&mut Browser>, prompt: u64, origin: Option<&CefString>,
            requested: u32, callback: Option<&mut PermissionPromptCallback>,
        ) -> i32 {
            let Some(callback) = callback else { return 0 };
            let table = [
                (4, Permission::Camera), (4096, Permission::Microphone), (256, Permission::Location),
                (32768, Permission::Notifications), (16, Permission::Clipboard),
            ];
            let request = known(requested, &table)
                // Chromium would store this answer for another site's page.
                .zip(asker(browser, origin).filter(|(_, own)| *own))
                .and_then(|(wanted, asker)| {
                    Some((wait(self.id, Reply::Prompt(prompt, callback.clone()))?, wanted, asker))
                });
            if let Some((request, wanted, (origin, own))) = request {
                event(self.id, Event::Permission { request, origin, own, wanted });
            } else {
                // Refuse this time only, without storing an answer for the site.
                callback.cont(PermissionRequestResult::DISMISS);
            }
            1
        }

        fn on_dismiss_permission_prompt(
            &self, _browser: Option<&mut Browser>, prompt: u64, _result: PermissionRequestResult,
        ) {
            let gone = WAITING.with_borrow_mut(|waiting| {
                let request = waiting.iter().find_map(|(request, pending)| match &pending.reply {
                    Reply::Prompt(id, _) if *id == prompt && pending.tab == self.id => Some(*request),
                    _ => None,
                })?;
                waiting.remove(&request)
            });
            if gone.is_some() {
                event(self.id, Event::PermissionGone);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_with_any_unsupported_part_is_not_offered() {
        let table = [(2, Permission::Camera), (1, Permission::Microphone)];
        assert_eq!(
            known(3, &table),
            Some(vec![Permission::Camera, Permission::Microphone])
        );
        assert_eq!(known(1, &table), Some(vec![Permission::Microphone]));
        for flags in [0, 4, 8, 2 | 8, u32::MAX] {
            assert_eq!(known(flags, &table), None);
        }
    }
}
