pub mod file_manager;
pub mod main_screen;
pub mod proton_picker;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Screen {
    #[default]
    Main,
    SourceportPicker,
    IwadPicker,
    FileManager,
    ScreenshotFolderPicker,
    ProtonPicker,
}
