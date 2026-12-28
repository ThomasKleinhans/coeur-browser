//! Finds the login form of a page and fills it in, for the password module. The
//! script runs in the renderer, in the main frame only, when the shell asks for
//! it. Without the module nothing here is ever called.
use super::*;
use crate::vault::Secret;

const LOOK: &str = "login-look";
const FILL: &str = "login-fill";
const FORM: &str = "login-form";
const USED: &str = "login-used";
const SCRIPT: &str = include_str!("forms.js");
/// Longer texts are not a login.
const LONGEST: usize = 1000;

/// What a page answered. `forms.js` uses these numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Form {
    None,
    /// The name alone, with the password on the next page.
    Name,
    /// A password to fill in.
    Login,
    /// An account being created, or a password being changed.
    New,
    /// The password is already there.
    Full,
    /// Nothing was filled in.
    Unfilled,
    Filled,
}

impl Form {
    const ALL: [Self; 7] = [
        Self::None,
        Self::Name,
        Self::Login,
        Self::New,
        Self::Full,
        Self::Unfilled,
        Self::Filled,
    ];

    fn from_number(number: i32) -> Self {
        usize::try_from(number)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
            .unwrap_or(Self::None)
    }

    pub fn has_password(self) -> bool {
        matches!(self, Self::Login | Self::New | Self::Full)
    }
}

fn send(frame: &Frame, to: ProcessId, name: &str, fill: impl FnOnce(&ListValue)) {
    if let Some(mut message) = process_message_create(Some(&CefString::from(name)))
        && let Some(arguments) = message.argument_list()
    {
        fill(&arguments);
        frame.send_process_message(to, Some(&mut message));
    }
}

/// Asks what the page shows. With `listen`, it also reports the login that the
/// user sends from now on. The answer is `Event::Form`.
pub fn look(browser: &Browser, listen: bool) {
    if let Some(frame) = browser.main_frame() {
        send(&frame, ProcessId::RENDERER, LOOK, |list| {
            list.set_int(0, i32::from(listen));
        });
    }
}

/// Fills in the form if the page still has this origin. With `force`, what the
/// fields hold is replaced.
pub fn fill(browser: &Browser, origin: &str, name: &str, password: &Secret, force: bool) {
    let Some(frame) = browser.main_frame() else {
        return;
    };
    let url = CefString::from(&frame.url()).to_string();
    if crate::core::origin(&url).as_deref() != Some(origin) {
        return;
    }
    send(&frame, ProcessId::RENDERER, FILL, |list| {
        list.set_string(0, Some(&CefString::from(origin)));
        list.set_string(1, Some(&CefString::from(name)));
        list.set_string(2, Some(&CefString::from(password.as_str())));
        list.set_int(3, i32::from(force));
    });
}

fn text(list: &ListValue, index: usize) -> Secret {
    Secret::new(CefString::from(&list.string(index)).to_string())
}

/// Answer of a renderer, which may be compromised. The address comes from the
/// browser process, so a page can only speak for its own site.
pub(super) fn answered(
    frame: Option<&mut Frame>,
    message: Option<&mut ProcessMessage>,
) -> Option<Event> {
    let (frame, message) = (frame?, message?);
    if frame.is_main() == 0 {
        return None;
    }
    let list = message.argument_list()?;
    match CefString::from(&message.name()).to_string().as_str() {
        FORM => Some(Event::Form(Form::from_number(list.int(0)))),
        USED => {
            let (name, password) = (text(&list, 0), text(&list, 1));
            (name.len() <= LONGEST && password.len() <= LONGEST).then(|| Event::Login {
                url: CefString::from(&frame.url()).to_string(),
                name: crate::core::clean_label(&name, LONGEST),
                password,
            })
        }
        _ => None,
    }
}

wrap_v8_handler! {
    struct Report { frame: Frame }
    impl V8Handler {
        fn execute(
            &self, _name: Option<&CefString>, _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>, _result: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> i32 {
            let read = |index: usize| {
                let value = arguments?.get(index)?.as_ref().filter(|v| v.is_string() != 0)?;
                Some(CefString::from(&value.string_value()))
            };
            if let (Some(name), Some(password)) = (read(0), read(1)) {
                send(&self.frame, ProcessId::BROWSER, USED, |list| {
                    list.set_string(0, Some(&name));
                    list.set_string(1, Some(&password));
                });
            }
            1
        }
    }
}

/// Runs the script with its three arguments, inside the page.
fn run(frame: &Frame, arguments: impl FnOnce() -> [Option<V8Value>; 3]) -> Option<i32> {
    let mut context = frame.v8_context()?;
    let (mut function, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(SCRIPT.trim_end())),
        None,
        0,
        Some(&mut function),
        Some(&mut exception),
    );
    let function = function.filter(|value| value.is_function() != 0)?;
    // Values can only be made while their context is entered.
    if context.enter() == 0 {
        return None;
    }
    let arguments = arguments();
    let value = function.execute_function_with_context(Some(&mut context), None, Some(&arguments));
    context.exit();
    value
        .filter(|value| value.is_int() != 0)
        .map(|value| value.int_value())
}

/// Main thread of a renderer process, in the sandbox. False for other messages.
pub(super) fn received(frame: &Frame, message: &ProcessMessage) -> bool {
    let name = CefString::from(&message.name()).to_string();
    let Some(list) = message.argument_list() else {
        return false;
    };
    let empty = || v8_value_create_undefined();
    let number = match name.as_str() {
        LOOK => {
            let listen = list.int(0) != 0;
            run(frame, || {
                let mut report = Report::new(frame.clone());
                let tell = listen
                    .then(|| {
                        v8_value_create_function(
                            Some(&CefString::from("report")),
                            Some(&mut report),
                        )
                    })
                    .flatten();
                [tell.or_else(empty), empty(), empty()]
            })
        }
        FILL => {
            // The page may have changed on the way.
            let url = CefString::from(&frame.url()).to_string();
            if crate::core::origin(&url).as_deref() != Some(text(&list, 0).as_str()) {
                return true;
            }
            run(frame, || {
                let login = v8_value_create_array(2);
                if let Some(login) = &login {
                    for index in 0..2 {
                        let mut value =
                            v8_value_create_string(Some(&CefString::from(&list.string(index + 1))));
                        login.set_value_byindex(index as i32, value.as_mut());
                    }
                }
                [empty(), login, v8_value_create_bool(list.int(3))]
            })
        }
        _ => return false,
    };
    send(frame, ProcessId::BROWSER, FORM, |list| {
        list.set_int(0, number.unwrap_or(0));
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unexpected_answers_are_no_form() {
        assert_eq!(Form::from_number(2), Form::Login);
        assert_eq!(Form::from_number(6), Form::Filled);
        for number in [-1, 7, i32::MAX] {
            assert_eq!(Form::from_number(number), Form::None);
        }
    }
}
