//! The window's own title bar and edges (ADR 0035). macOS keeps its native
//! title bar, so there only the tools are drawn.

use iced::widget::{Space, button, column, container, mouse_area, row};
use iced::window::Direction;
use iced::{Element, Length, alignment};

use crate::Message;
use crate::ui::{self, Icon, Style};

/// Height of the bar.
pub const HEIGHT: f32 = 44.0;

/// Room kept for the buttons on each side of the search.
const SIDES: f32 = 120.0;

/// Width of the edges that resize the window.
const EDGE: f32 = 5.0;

/// Whether the window draws its own frame.
pub const OWN_FRAME: bool = !cfg!(target_os = "macos");

/// The bar: the sidebar's button, the way into the command palette and, with
/// an own frame, the window's buttons. The rest of it moves the window.
pub fn view<'a>(style: Style, palette_shortcut: Option<String>) -> Element<'a, Message> {
    let search = button(
        row![
            Icon::Search.view(14.0, style.muted),
            container(ui::label("Search commands", ui::SMALL, style.muted)).width(Length::Fill),
            ui::label(palette_shortcut.unwrap_or_default(), ui::SMALL, style.muted),
        ]
        .spacing(8)
        .align_y(alignment::Vertical::Center),
    )
    .on_press(Message::OpenPalette)
    .width(Length::Fill)
    .padding([5.0, 10.0])
    .style(move |theme, status| button::Style {
        border: iced::Border {
            color: style.line,
            width: 1.0,
            radius: ui::RADIUS.into(),
        },
        ..ui::row_style(style, false)(theme, status)
    });
    let mut buttons = row![
        ui::icon_button(
            Icon::Sidebar,
            "Show or hide the sidebar",
            style,
            Message::SidebarClicked
        ),
        Space::new().width(Length::Fill),
    ]
    .spacing(4)
    .align_y(alignment::Vertical::Center);
    buttons = buttons.push(ui::icon_button(
        Icon::Settings,
        "Settings",
        style,
        Message::SettingsClicked,
    ));
    if OWN_FRAME {
        buttons = buttons
            .push(ui::icon_button(
                Icon::Minimize,
                "Minimize",
                style,
                Message::WindowMinimize,
            ))
            .push(ui::icon_button(
                Icon::Maximize,
                "Maximize or restore",
                style,
                Message::WindowMaximize,
            ))
            .push(ui::icon_button(
                Icon::Close,
                "Close",
                style,
                Message::WindowClose,
            ));
    }
    let buttons = container(buttons)
        .height(HEIGHT)
        .padding([0.0, 10.0])
        .align_y(alignment::Vertical::Center);
    // In the middle of the window, whatever is on each side, and narrower
    // before it could reach the buttons.
    let search = container(container(search).max_width(360.0))
        .height(HEIGHT)
        .padding([0.0, SIDES])
        .center_x(Length::Fill)
        .align_y(alignment::Vertical::Center);
    let bar = iced::widget::stack![buttons, search].height(HEIGHT);
    if !OWN_FRAME {
        return bar.into();
    }
    mouse_area(bar)
        .on_press(Message::WindowDrag)
        .on_double_click(Message::WindowMaximize)
        .into()
}

/// The window's edges and corners, over everything else: dragging them
/// resizes it.
pub fn edges<'a>() -> Element<'a, Message> {
    use Direction as D;
    use iced::mouse::Interaction as I;
    let edge = |direction: D, cursor: I, width: Length, height: Length| {
        mouse_area(Space::new().width(width).height(height))
            .interaction(cursor)
            .on_press(Message::WindowResize(direction))
    };
    let side = Length::Fixed(EDGE);
    let fill = Length::Fill;
    let (across, along) = (I::ResizingHorizontally, I::ResizingVertically);
    let (down, up) = (I::ResizingDiagonallyDown, I::ResizingDiagonallyUp);
    column![
        row![
            edge(D::NorthWest, down, side, side),
            edge(D::North, along, fill, side),
            edge(D::NorthEast, up, side, side),
        ],
        row![
            edge(D::West, across, side, fill),
            Space::new().width(fill).height(fill),
            edge(D::East, across, side, fill),
        ]
        .height(fill),
        row![
            edge(D::SouthWest, up, side, side),
            edge(D::South, along, fill, side),
            edge(D::SouthEast, down, side, side),
        ],
    ]
    .into()
}
