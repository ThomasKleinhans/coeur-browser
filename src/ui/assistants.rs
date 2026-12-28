//! The settings about AI assistants. Their pages run in other processes, see
//! `assistant`.
use super::*;
use crate::{
    assistant::{self, Setup},
    core::{Page, Section},
    storage,
};

impl Shell {
    pub(super) fn shows_assistants(&self) -> bool {
        self.open.page == Some(Page::Settings(Section::Assistants))
    }

    /// Whether the access is on, and whether an assistant uses it now.
    pub(super) fn assistants(&self) -> (bool, bool) {
        if !self.shows_assistants() && !self.shows_modules() {
            return (false, false);
        }
        let on = crate::profile_path().is_some_and(|root| assistant::is_on(&root));
        (on, assistant::is_active())
    }

    pub(super) fn toggle_assistants(&mut self) {
        let Some(root) = crate::profile_path() else {
            return;
        };
        let on = assistant::is_on(&root);
        let changed = if on {
            assistant::stop();
            assistant::turn_off(&root)
        } else {
            assistant::turn_on(&root)
        };
        match (changed, on) {
            (Err(_), _) => {
                self.say("This could not be changed. Check access to the profile folder.");
            }
            (Ok(()), true) => self.say("AI assistants can no longer use Coeur."),
            (Ok(()), false) => self.message(
                "Now connect an assistant.".to_owned(),
                Some((
                    "Settings",
                    Command::OpenPage(Page::Settings(Section::Assistants)),
                )),
            ),
        }
    }

    pub(super) fn copy_setup(&mut self, setup: Setup) {
        let text = crate::profile_path().and_then(|root| assistant::setup_text(&root, setup));
        let owner = self.window.window_handle().0.cast();
        let copied = text.is_some_and(|text| crate::clipboard::copy(owner, &text));
        self.say(if copied {
            "Copied. The setup holds a secret key: paste it only in the assistant."
        } else {
            "The setup could not be copied. Try again."
        });
    }

    pub(super) fn new_assistant_key(&mut self) {
        assistant::stop();
        let made = crate::profile_path().is_some_and(|root| assistant::new_key(&root).is_ok());
        self.say(if made {
            "New key ready. Copy the setup again for each assistant."
        } else {
            "The key could not be changed. Check access to the profile folder."
        });
    }

    pub(super) fn stop_assistant(&mut self) {
        assistant::stop();
        self.say("Assistant stopped. It has to ask you before it can go on.");
    }

    /// Its own process erases the data when it ends, if it is running.
    pub(super) fn forget_assistant() -> bool {
        let Some(profile) = crate::profile_path().map(|root| assistant::profile(&root)) else {
            return false;
        };
        if !profile.is_dir() {
            return true;
        }
        let asked = storage::request_erase(&profile).is_ok();
        assistant::stop();
        storage::erase_pending(&profile);
        asked
    }

    pub(super) fn erase_assistant(&mut self) {
        self.say(if Self::forget_assistant() {
            "Browsing data of the assistants erased."
        } else {
            "Some data could not be erased. Check access to the profile folder and try again."
        });
    }
}
