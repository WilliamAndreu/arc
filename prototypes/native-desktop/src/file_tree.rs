use eframe::egui;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const MAX_TREE_DEPTH: usize = 128;

#[derive(Default)]
pub struct FileTree {
    directories: BTreeMap<OsString, FileTree>,
    files: Vec<OsString>,
}

impl FileTree {
    pub fn from_paths(paths: Vec<PathBuf>) -> Result<Self, String> {
        let mut tree = Self::default();
        for path in paths {
            let mut parts = path.components();
            let Some(name) = parts.next_back() else {
                continue;
            };
            if parts.clone().count() > MAX_TREE_DEPTH {
                return Err("The repository contains a path too deep for the file tree.".to_owned());
            }
            let mut folder = &mut tree;
            for part in parts {
                folder = folder
                    .directories
                    .entry(part.as_os_str().to_owned())
                    .or_default();
            }
            folder.files.push(name.as_os_str().to_owned());
        }
        Ok(tree)
    }

    pub fn show(&self, ui: &mut egui::Ui) -> Option<PathBuf> {
        if self.files.is_empty() && self.directories.is_empty() {
            ui.label("No repository files");
            return None;
        }
        let mut selected = None;
        egui::ScrollArea::vertical().show(ui, |ui| {
            self.show_folder(ui, Path::new(""), &mut selected);
        });
        selected
    }

    fn show_folder(&self, ui: &mut egui::Ui, path: &Path, selected: &mut Option<PathBuf>) {
        for (name, folder) in &self.directories {
            let directory = path.join(name);
            egui::CollapsingHeader::new(name.to_string_lossy())
                .id_salt(&directory)
                .show(ui, |ui| folder.show_folder(ui, &directory, selected));
        }
        for name in &self.files {
            let file = path.join(name);
            ui.push_id(&file, |ui| {
                if ui
                    .button(egui::RichText::new(name.to_string_lossy()))
                    .on_hover_text(file.to_string_lossy())
                    .clicked()
                {
                    *selected = Some(file.clone());
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_paths_by_directory_and_keeps_native_names() {
        let tree = FileTree::from_paths(vec![
            PathBuf::from("src").join("main.rs"),
            PathBuf::from("src").join("nested").join("hello world.rs"),
            PathBuf::from("Cargo.toml"),
        ])
        .unwrap();
        assert_eq!(tree.files, ["Cargo.toml"]);
        let src = &tree.directories[std::ffi::OsStr::new("src")];
        assert_eq!(src.files, ["main.rs"]);
        assert_eq!(
            src.directories[std::ffi::OsStr::new("nested")].files,
            ["hello world.rs"]
        );
    }
}
