use crate::ArcDesktop;
use eframe::{egui, App, Frame, NativeOptions};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

pub fn launch(options: NativeOptions, marker: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let completed = Rc::new(Cell::new(false));
    let app_completed = Rc::clone(&completed);
    let data_directory = marker.with_extension("data");
    eframe::run_native(
        "Arc",
        options,
        Box::new(move |creation| {
            Ok(Box::new(LaunchCheck {
                app: ArcDesktop::new(&creation.egui_ctx, Some(data_directory)),
                drew_home: false,
                completed: app_completed,
            }))
        }),
    )?;
    if !completed.get() {
        return Err("Arc closed before its workspace finished loading".into());
    }
    std::fs::write(marker, "Arc workspace started\n")?;
    Ok(())
}

struct LaunchCheck {
    app: ArcDesktop,
    drew_home: bool,
    completed: Rc<Cell<bool>>,
}

impl App for LaunchCheck {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut Frame) {
        self.app.ui(ui, frame);
        if self.drew_home {
            self.completed.set(true);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.app.activity.is_some() {
            // Let eframe present the populated Home before requesting closure.
            self.drew_home = true;
            ui.ctx().request_repaint();
        }
    }
}
