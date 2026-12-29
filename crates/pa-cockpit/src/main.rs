mod config;
mod controls;
mod focus;
mod icons;
mod state;
mod theme;
mod views;

#[cfg(test)]
mod acceptance_tests;

#[cfg(test)]
mod state_tests;

use iced::keyboard::key::{Code, Named, Physical};
use iced::{Element, Event, Subscription, Theme, event, keyboard};

use state::{Cockpit, Message};

pub fn main() -> iced::Result {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("pa-cockpit {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    iced::application(Cockpit::boot, Cockpit::update, view)
        .title(title)
        .theme(app_theme)
        .subscription(subscription)
        .window(iced::window::Settings {
            size: iced::Size::new(1280.0, 800.0),
            exit_on_close_request: false,
            min_size: Some(iced::Size::new(640.0, 460.0)),
            #[cfg(target_os = "linux")]
            platform_specific: iced::window::settings::PlatformSpecific {
                application_id: String::from("pa-cockpit"),
                ..Default::default()
            },
            ..Default::default()
        })
        .run()
}

fn title(_app: &Cockpit) -> String {
    String::from("Plugin Agent Cockpit")
}

fn app_theme(app: &Cockpit) -> Theme {
    match app.theme_mode {
        config::AppTheme::Dark => Theme::Dark,
        config::AppTheme::Light => Theme::Light,
    }
}

fn subscription(_app: &Cockpit) -> Subscription<Message> {
    event::listen_with(|evt, status, _id| match evt {
        Event::Window(iced::window::Event::CloseRequested) => Some(Message::RequestExit),
        Event::Window(iced::window::Event::Resized(size)) => {
            Some(Message::WindowResized(size.width, size.height))
        }
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            modifiers,
            ..
        }) => map_shortcut(&modified_key, physical_key, modifiers, status)
            .or_else(|| map_shortcut(&key, physical_key, modifiers, status)),
        _ => None,
    })
}

fn map_shortcut(
    key: &keyboard::Key,
    physical_key: Physical,
    modifiers: keyboard::Modifiers,
    status: event::Status,
) -> Option<Message> {
    if matches!(key, keyboard::Key::Named(Named::Escape))
        || (matches!(key, keyboard::Key::Unidentified)
            && matches!(physical_key, Physical::Code(Code::Escape)))
    {
        return Some(Message::DismissTop);
    }

    if matches!(key, keyboard::Key::Named(Named::Tab)) && !modifiers.command() {
        return Some(Message::CycleFocus(modifiers.shift()));
    }
    if modifiers.command() && !modifiers.alt() {
        if let keyboard::Key::Character(ch) = key {
            match ch.as_str().to_ascii_lowercase().as_str() {
                "s" | "\u{13}" if !modifiers.shift() => return Some(Message::SaveShortcut),
                "b" | "\u{02}" => {
                    return Some(if modifiers.shift() {
                        Message::ToggleRightSidebar
                    } else {
                        Message::ToggleSidebar
                    });
                }
                "\\" | "\u{1c}" => return Some(Message::ToggleRightSidebar),
                "," => return Some(Message::ToggleSettings),
                "f" | "k" | "\u{06}" | "\u{0b}" => return Some(Message::FocusSearch),
                "n" | "\u{0e}" => return Some(Message::OpenCreateProject),
                _ => {}
            }
        }
        if let Physical::Code(code) = physical_key {
            return match code {
                Code::KeyS if !modifiers.shift() => Some(Message::SaveShortcut),
                Code::KeyB => Some(if modifiers.shift() {
                    Message::ToggleRightSidebar
                } else {
                    Message::ToggleSidebar
                }),
                Code::Backslash => Some(Message::ToggleRightSidebar),
                Code::Comma => Some(Message::ToggleSettings),
                Code::KeyF | Code::KeyK => Some(Message::FocusSearch),
                Code::KeyN => Some(Message::OpenCreateProject),
                _ => None,
            };
        }
    }

    if status == event::Status::Ignored && modifiers.alt() && !modifiers.command() {
        return match key {
            keyboard::Key::Named(Named::ArrowLeft) => Some(Message::NavigateBack),
            keyboard::Key::Named(Named::ArrowRight) => Some(Message::NavigateForward),
            _ => None,
        };
    }

    None
}

fn view(app: &Cockpit) -> Element<'_, Message> {
    views::root_view(app)
}
