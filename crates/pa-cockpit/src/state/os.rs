//! OS integration helpers (blocking task spawn, native dialogs, file manager, symlink check).

use std::fs;
use std::path::{Component, Path};
use std::process::Command;

use iced::Task;

pub(crate) fn spawn_blocking_task<T, F, M>(
    work: F,
    map: impl FnOnce(Option<T>) -> M + Send + 'static,
) -> Task<M>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    M: Send + 'static,
{
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    Task::perform(async move { rx.await.ok() }, map)
}

pub(crate) fn has_no_symlink_components(base: &Path, rel: &Path) -> bool {
    let mut cur = base.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return false;
                        }
                    }
                    Err(_) => return false,
                }
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    true
}

fn pick_native_dialog(zenity_args: &[&str], kdialog_args: &[&str]) -> Option<String> {
    if let Ok(out) = Command::new("zenity").args(zenity_args).output()
        && out.status.success()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    if let Ok(out) = Command::new("kdialog").args(kdialog_args).output()
        && out.status.success()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    None
}

pub(crate) fn pick_folder_native() -> Option<String> {
    pick_native_dialog(
        &[
            "--file-selection",
            "--directory",
            "--title=Select Project Folder",
        ],
        &["--getexistingdirectory", "."],
    )
}

pub(crate) fn pick_file_native() -> Option<String> {
    pick_native_dialog(
        &["--file-selection", "--title=Open Skill or Config File"],
        &["--getopenfilename", "."],
    )
}

#[cfg(test)]
pub(crate) fn open_in_file_manager(_path: &Path) -> bool {
    true
}

#[cfg(not(test))]
pub(crate) fn open_in_file_manager(path: &Path) -> bool {
    Command::new("xdg-open").arg(path).spawn().is_ok()
}

pub(super) fn open_terminal(root: &Path) -> bool {
    // The project path is passed as the working directory, never as shell input.
    [
        "xdg-terminal-exec",
        "x-terminal-emulator",
        "foot",
        "kitty",
        "alacritty",
        "xterm",
    ]
    .into_iter()
    .any(|program| Command::new(program).current_dir(root).spawn().is_ok())
}
