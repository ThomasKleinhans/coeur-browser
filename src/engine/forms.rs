//! Finds the login form of a page and fills it in, for the password module. The
//! script runs in the renderer, in the main frame only, when the shell asks for
//! it. Without the module nothing here is ever called. Cards and addresses are
//! also given to the frames of the same site, and cards to those of the services
//! that take payments for other sites.
use super::*;
use crate::vault::Secret;

const LOOK: &str = "login-look";
const FILL: &str = "login-fill";
const FORM: &str = "login-form";
const USED: &str = "login-used";
const DETAILS: &str = "details-fill";
const TAKEN: &str = "details-taken";
const SCRIPT: &str = include_str!("forms.js");
const DETAILS_SCRIPT: &str = include_str!("details.js");
/// Hosts whose frames hold the fields for the card in the pages of shops.
const PAYMENTS: [&str; 9] = [
    "js.stripe.com",
    "checkout.stripe.com",
    "checkout.shopifycs.com",
    "checkoutshopper-live.adyen.com",
    "checkoutshopper-live-us.adyen.com",
    "assets.braintreegateway.com",
    "js.mollie.com",
    "secure.payplug.com",
    "frames.checkout.com",
];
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

/// Whether a frame may get the details that the user gives to this origin.
fn trusted(frame: &str, origin: &str, card: bool) -> bool {
    crate::core::origin(frame).as_deref() == Some(origin)
        || card
            && url::Url::parse(frame).is_ok_and(|url| {
                url.scheme() == "https"
                    && url.port().is_none()
                    && url.host_str().is_some_and(|host| PAYMENTS.contains(&host))
            })
}

/// Fills in a card or an address if the page still has this origin. Returns how
/// many frames answer with `Event::Details`.
pub fn fill_details(
    browser: &Browser,
    origin: &str,
    details: &[(&'static str, Secret)],
    card: bool,
) -> usize {
    let address = |frame: &Frame| CefString::from(&frame.url()).to_string();
    let main = browser.main_frame().map(|frame| address(&frame));
    if main.and_then(|url| crate::core::origin(&url)).as_deref() != Some(origin) {
        return 0;
    }
    let mut list = CefStringList::new();
    browser.frame_identifiers(Some(&mut list));
    let mut asked = 0;
    for id in list {
        let frame = browser.frame_by_identifier(Some(&CefString::from(id.as_str())));
        let Some((frame, url)) = frame.map(|frame| (frame.clone(), address(&frame))) else {
            continue;
        };
        let Some(own) = crate::core::origin(&url).filter(|_| trusted(&url, origin, card)) else {
            continue;
        };
        send(&frame, ProcessId::RENDERER, DETAILS, |list| {
            list.set_string(0, Some(&CefString::from(own.as_str())));
            for (index, (name, value)) in details.iter().enumerate() {
                list.set_string(index * 2 + 1, Some(&CefString::from(*name)));
                list.set_string(index * 2 + 2, Some(&CefString::from(value.as_str())));
            }
        });
        asked += 1;
    }
    asked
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
    let list = message.argument_list()?;
    if CefString::from(&message.name()).to_string() == TAKEN {
        return Some(Event::Details(list.int(0) > 0));
    }
    if frame.is_main() == 0 {
        return None;
    }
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

/// Runs a script with its arguments, inside the page.
fn run(
    frame: &Frame,
    script: &str,
    arguments: impl FnOnce() -> Vec<Option<V8Value>>,
) -> Option<i32> {
    let mut context = frame.v8_context()?;
    let (mut function, mut exception) = (None, None);
    context.eval(
        Some(&CefString::from(script.trim_end())),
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

/// These texts of a message, for a script.
fn array(list: &ListValue, places: std::ops::Range<usize>) -> Option<V8Value> {
    let array = v8_value_create_array(places.len() as i32)?;
    for (index, place) in places.enumerate() {
        let mut value = v8_value_create_string(Some(&CefString::from(&list.string(place))));
        array.set_value_byindex(index as i32, value.as_mut());
    }
    Some(array)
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
            run(frame, SCRIPT, || {
                let mut report = Report::new(frame.clone());
                let tell = listen
                    .then(|| {
                        v8_value_create_function(
                            Some(&CefString::from("report")),
                            Some(&mut report),
                        )
                    })
                    .flatten();
                vec![tell.or_else(empty), empty(), empty()]
            })
        }
        FILL => {
            // The page may have changed on the way.
            let url = CefString::from(&frame.url()).to_string();
            if crate::core::origin(&url).as_deref() != Some(text(&list, 0).as_str()) {
                return true;
            }
            run(frame, SCRIPT, || {
                let login = array(&list, 1..3);
                vec![empty(), login, v8_value_create_bool(list.int(3))]
            })
        }
        DETAILS => {
            let url = CefString::from(&frame.url()).to_string();
            let known = crate::core::origin(&url).as_deref() == Some(text(&list, 0).as_str());
            let taken = known
                .then(|| run(frame, DETAILS_SCRIPT, || vec![array(&list, 1..list.size())]))
                .flatten();
            send(frame, ProcessId::BROWSER, TAKEN, |list| {
                list.set_int(0, taken.unwrap_or(0));
            });
            return true;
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
    fn details_stay_with_the_site_and_who_takes_its_payments() {
        let shop = "https://shop.example";
        assert!(trusted("https://shop.example/pay", shop, false));
        assert!(trusted("https://js.stripe.com/v3/card.html", shop, true));
        for (frame, card) in [
            ("https://js.stripe.com/v3/card.html", false),
            ("https://ads.example/", true),
            ("http://js.stripe.com/", true),
            ("https://js.stripe.com:8443/", true),
            ("https://js.stripe.com.evil.example/", true),
            ("about:blank", true),
            ("", true),
        ] {
            assert!(!trusted(frame, shop, card), "{frame}");
        }
    }

    #[test]
    fn unexpected_answers_are_no_form() {
        assert_eq!(Form::from_number(2), Form::Login);
        assert_eq!(Form::from_number(6), Form::Filled);
        for number in [-1, 7, i32::MAX] {
            assert_eq!(Form::from_number(number), Form::None);
        }
    }
}
