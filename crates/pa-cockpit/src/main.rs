use iced::widget::{button, column, container, row, rule, text};
use iced::{Element, Length, Theme};
use pa_adapters::DEFAULT_ECC_REPO_URL;
use pa_core::PlatformTarget;

pub fn main() -> iced::Result {
    iced::application(Cockpit::default, Cockpit::update, Cockpit::view)
        .title(Cockpit::title)
        .theme(Cockpit::theme)
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum NavTab {
    #[default]
    Sources,
    ProjectInjector,
    DiffAndSync,
}

#[derive(Debug, Clone, Copy)]
enum Message {
    SelectTab(NavTab),
}

#[derive(Debug, Default)]
struct Cockpit {
    active_tab: NavTab,
}

impl Cockpit {
    fn title(&self) -> String {
        String::from("Plugin Agent Cockpit")
    }

    fn theme(&self) -> Theme {
        Theme::Dark
    }

    fn update(&mut self, message: Message) {
        match message {
            Message::SelectTab(tab) => {
                self.active_tab = tab;
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let sidebar = column![
            text("Plugin Agent").size(20),
            text("Cockpit v0.1.0").size(12),
            rule::horizontal(1),
            nav_button("Sources (ECC)", NavTab::Sources, self.active_tab),
            nav_button("Project Injector", NavTab::ProjectInjector, self.active_tab),
            nav_button("Diff & Sync", NavTab::DiffAndSync, self.active_tab),
        ]
        .spacing(10)
        .padding(16)
        .width(Length::Fixed(220.0));

        let body: Element<'_, Message> = match self.active_tab {
            NavTab::Sources => column![
                text("Upstream Sources").size(22),
                text(format!("ECC Upstream: {DEFAULT_ECC_REPO_URL}")),
                text("Local Plugins: ./plugins"),
                text("Source indexing and SHA pinning will land in Issue #41."),
            ]
            .spacing(12)
            .into(),
            NavTab::ProjectInjector => {
                let targets = PlatformTarget::ALL
                    .iter()
                    .map(|t| t.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                column![
                    text("Multi-Folder Project Injector").size(22),
                    text(format!("Supported targets: {targets}")),
                    text("Primary + Member folder injection and Local Overlay mode will land in Issue #42."),
                ]
                .spacing(12)
                .into()
            }
            NavTab::DiffAndSync => column![
                text("Diff Preview & Atomic Sync").size(22),
                text("Conflict-checked diff preview, token budget delta, and 1-click rollback will land in Issues #43–#44."),
            ]
            .spacing(12)
            .into(),
        };

        let content = container(body)
            .padding(24)
            .width(Length::Fill)
            .height(Length::Fill);

        row![sidebar, content]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

fn nav_button(label: &str, tab: NavTab, active: NavTab) -> Element<'_, Message> {
    let text_label = if tab == active {
        format!("• {label}")
    } else {
        label.to_string()
    };
    button(text(text_label))
        .width(Length::Fill)
        .on_press(Message::SelectTab(tab))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_navigation_tabs() {
        let mut app = Cockpit::default();
        assert_eq!(app.active_tab, NavTab::Sources);

        app.update(Message::SelectTab(NavTab::ProjectInjector));
        assert_eq!(app.active_tab, NavTab::ProjectInjector);

        app.update(Message::SelectTab(NavTab::DiffAndSync));
        assert_eq!(app.active_tab, NavTab::DiffAndSync);
    }
}
