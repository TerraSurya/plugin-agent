//! A single directory at a time keeps project browsing bounded.
use crate::{
    focus::button,
    state::{Cockpit, Message},
    theme,
};
use iced::widget::{Id, column, container, row, scrollable, text, text_input};
use iced::{Element, Length};

pub(super) fn browser(app: &Cockpit) -> Element<'_, Message> {
    let dir = &app.panes.directory;
    let mut entries = column![].spacing(4);
    let query = app.panes.filter.to_lowercase();
    for (path, folder) in &app.panes.entries {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let parent = dir.parent() == Some(path);
        if !parent && !name.to_lowercase().contains(&query) {
            continue;
        }
        let label = if parent {
            "↑ Parent folder".into()
        } else if *folder {
            format!("› {name}/")
        } else {
            name.into_owned()
        };
        let msg = if *folder {
            Message::BrowseFolder(path.clone())
        } else {
            Message::OpenWorkspaceFile(path.clone())
        };
        entries = entries.push(
            button(text(label).size(12))
                .width(Length::Fill)
                .style(theme::borderless_row_button(
                    app.inspected_file.as_ref().is_some_and(|f| f.path == *path),
                ))
                .on_press(msg),
        );
    }
    let width = if app.editor_width() >= 556. {
        Length::Fixed(176.)
    } else {
        Length::Fill
    };
    container(
        column![
            row![
                text("Files").size(14).width(Length::Fill),
                button("Close")
                    .id("close-files")
                    .style(theme::secondary_button)
                    .on_press(Message::ToggleFiles)
            ],
            text_input("Filter files", &app.panes.filter)
                .id(Id::new("files-filter"))
                .size(12)
                .padding(6)
                .on_input(Message::FileFilter)
                .style(theme::plain_input),
            scrollable(entries).id("files-scroll").height(Length::Fill)
        ]
        .spacing(8),
    )
    .width(width)
    .height(Length::Fill)
    .into()
}
