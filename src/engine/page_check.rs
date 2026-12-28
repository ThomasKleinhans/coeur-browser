//! Asks the frames of a page whether a reload would lose something. The script
//! runs inside each renderer and answers with a number. No page data comes back,
//! and pages get no way to call the browser.
use super::*;

const MESSAGE: &str = "sleep-check";
const SCRIPT: &str = include_str!("page_check.js");

/// What a frame answered. `page_check.js` uses these numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Verdict {
    Free,
    /// Free, with a video or a sound that was started and is now paused.
    Paused,
    Edited,
    Playing,
    /// A document or a drawing whose state cannot come back.
    Stateful,
    /// The page asks to confirm before it is left.
    Unsaved,
    Offline,
    /// No usable answer.
    Unknown,
}

impl Verdict {
    const ALL: [Self; 7] = [
        Self::Free,
        Self::Paused,
        Self::Edited,
        Self::Playing,
        Self::Stateful,
        Self::Unsaved,
        Self::Offline,
    ];

    fn from_number(number: i32) -> Self {
        usize::try_from(number)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
            .unwrap_or(Self::Unknown)
    }
}

/// Sends the question to every frame. Each one answers with `Event::Checked`.
/// Returns how many answers to expect, or None when a frame cannot be asked.
pub fn ask_frames(browser: &Browser, token: i32, leaving: bool) -> Option<usize> {
    let mut list = CefStringList::new();
    browser.frame_identifiers(Some(&mut list));
    let frames: Option<Vec<Frame>> = list
        .into_iter()
        .map(|id| browser.frame_by_identifier(Some(&CefString::from(id.as_str()))))
        .collect();
    let frames = frames.filter(|frames| !frames.is_empty())?;
    for frame in &frames {
        let mut message = message(token, i32::from(leaving))?;
        frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
    }
    Some(frames.len())
}

fn message(token: i32, value: i32) -> Option<ProcessMessage> {
    let message = process_message_create(Some(&CefString::from(MESSAGE)))?;
    let arguments = message.argument_list()?;
    arguments.set_int(0, token);
    arguments.set_int(1, value);
    Some(message)
}

fn read(message: Option<&mut ProcessMessage>) -> Option<(i32, i32)> {
    let message = message?;
    if CefString::from(&message.name()).to_string() != MESSAGE {
        return None;
    }
    let arguments = message.argument_list()?;
    (arguments.size() == 2).then(|| (arguments.int(0), arguments.int(1)))
}

/// Answer of a renderer, which may be compromised. It can only decide whether
/// its own tab sleeps.
pub(super) fn answered(message: Option<&mut ProcessMessage>) -> Option<Event> {
    read(message).map(|(token, number)| Event::Checked(token, Verdict::from_number(number)))
}

fn check(frame: &Frame, leaving: bool) -> Option<i32> {
    let code = format!("{}({leaving})", SCRIPT.trim_end());
    let mut value = None;
    let mut exception = None;
    let done = frame.v8_context()?.eval(
        Some(&CefString::from(code.as_str())),
        None,
        0,
        Some(&mut value),
        Some(&mut exception),
    );
    value
        .filter(|value| done != 0 && value.is_int() != 0)
        .map(|value| value.int_value())
}

wrap_render_process_handler! {
    struct Renderer {}
    impl RenderProcessHandler {
        // Main thread of a renderer process, in the sandbox.
        fn on_process_message_received(
            &self, _browser: Option<&mut Browser>, frame: Option<&mut Frame>,
            source: ProcessId, received: Option<&mut ProcessMessage>,
        ) -> i32 {
            let mut received = received;
            let Some(frame) = frame else { return 0 };
            let Some((token, leaving)) = read(received.as_deref_mut()) else {
                let known = source == ProcessId::BROWSER
                    && received.is_some_and(|message| forms::received(frame, message));
                return i32::from(known);
            };
            if source == ProcessId::BROWSER {
                let number = check(frame, leaving != 0).unwrap_or(-1);
                if let Some(mut reply) = message(token, number) {
                    frame.send_process_message(ProcessId::BROWSER, Some(&mut reply));
                }
            }
            1
        }
    }
}

wrap_app! {
    struct Child {}
    impl App {
        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(Renderer::new())
        }
    }
}

/// For the processes that Chromium starts, before their role is known.
pub fn child_app() -> App {
    Child::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unexpected_answers_never_allow_sleep() {
        assert_eq!(Verdict::from_number(0), Verdict::Free);
        assert_eq!(Verdict::from_number(6), Verdict::Offline);
        for number in [-1, 7, i32::MIN, i32::MAX] {
            assert_eq!(Verdict::from_number(number), Verdict::Unknown);
        }
    }
}
