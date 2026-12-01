//! An input method for what is typed without a text field: the search, the
//! name of a session, the palette and the list of commands read the keyboard
//! themselves (ADR 0053).

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{
    Clipboard, InputMethod, Shell, Widget, input_method, mouse, renderer as drawing,
};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, window};

use crate::Message;

/// Draws nothing: asks for the input method, and passes on what it writes.
struct Ime {
    place: Rectangle,
    written: fn(String) -> Message,
}

/// What is being composed.
#[derive(Default)]
struct Composing(Option<input_method::Preedit>);

/// Takes what an input method writes, whose window shows at `place`.
pub fn take<'a>(place: Rectangle, written: fn(String) -> Message) -> Element<'a, Message> {
    Element::new(Ime { place, written })
}

impl Widget<Message, Theme, Renderer> for Ime {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Composing>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Composing::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::ZERO)
    }

    fn draw(
        &self,
        _: &Tree,
        _: &mut Renderer,
        _: &Theme,
        _: &drawing::Style,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let Composing(composing) = tree.state.downcast_mut::<Composing>();
        match event {
            Event::InputMethod(input_method::Event::Opened | input_method::Event::Closed) => {
                *composing = None;
                shell.request_redraw();
            }
            Event::InputMethod(input_method::Event::Preedit(content, selection)) => {
                *composing = (!content.is_empty()).then(|| input_method::Preedit {
                    content: content.clone(),
                    selection: selection.clone(),
                    text_size: None,
                });
                shell.request_redraw();
            }
            Event::InputMethod(input_method::Event::Commit(text)) => {
                *composing = None;
                shell.publish((self.written)(text.clone()));
                shell.capture_event();
            }
            Event::Window(window::Event::RedrawRequested(_)) => {
                shell.request_input_method(&InputMethod::Enabled {
                    cursor: self.place,
                    purpose: input_method::Purpose::Normal,
                    preedit: composing.as_ref().map(input_method::Preedit::as_ref),
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::Point;

    /// What the widget publishes and asks for, given `events`.
    fn run(events: &[Event]) -> (Vec<Message>, Option<String>) {
        use iced::advanced::renderer::Headless;
        let renderer = iced::futures::executor::block_on(<Renderer as Headless>::new(
            iced::Font::MONOSPACE,
            iced::Pixels(14.0),
            Some("tiny-skia"),
        ))
        .expect("software renderer");
        let place = Rectangle::new(Point::new(10.0, 20.0), Size::new(1.0, 18.0));
        let mut element = take(place, |text| {
            Message::SearchKey(
                iced::keyboard::Key::Unidentified,
                iced::keyboard::Modifiers::empty(),
                Some(text),
            )
        });
        let mut tree = Tree::new(&element);
        let limits = layout::Limits::new(Size::ZERO, Size::new(100.0, 100.0));
        let node = element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits);
        let mut messages = Vec::new();
        let mut composing = None;
        for event in events {
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                &mut tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(Size::new(100.0, 100.0)),
            );
            if let InputMethod::Enabled { preedit, .. } = shell.input_method() {
                composing = Some(
                    preedit
                        .as_ref()
                        .map_or(String::new(), |p| p.content.clone()),
                );
            }
        }
        (messages, composing)
    }

    #[test]
    fn what_is_written_is_passed_on_and_what_is_composed_is_shown() {
        let redraw = || {
            let now = std::time::Instant::now();
            Event::Window(window::Event::RedrawRequested(now))
        };
        let compose =
            |text: &str| Event::InputMethod(input_method::Event::Preedit(text.to_owned(), None));
        let (messages, asked) = run(&[redraw()]);
        assert!(messages.is_empty());
        assert_eq!(asked.as_deref(), Some(""));
        let (messages, asked) = run(&[compose("にほ"), redraw()]);
        assert!(messages.is_empty(), "not written yet");
        assert_eq!(asked.as_deref(), Some("にほ"));
        let commit = Event::InputMethod(input_method::Event::Commit("日本".to_owned()));
        let (messages, asked) = run(&[compose("にほ"), commit, redraw()]);
        assert_eq!(asked.as_deref(), Some(""));
        assert!(
            matches!(&messages[..], [Message::SearchKey(_, _, Some(text))] if text == "日本"),
            "{messages:?}"
        );
    }
}
