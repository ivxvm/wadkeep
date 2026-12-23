pub mod about_screen;
pub mod commandline;
pub mod demo_manager;
pub mod file_browser;
pub mod file_manager;
pub mod iwad_picker;
pub mod levelstat_screen;
mod main_layout;
pub mod main_screen;
pub mod profile_options;
pub mod proton_picker;
pub mod sourceport_picker;
pub mod warp_screen;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Screen {
    #[default]
    Main,
    SourceportPicker,
    SourceportFileBrowser,
    FlatpakPicker,
    IwadPicker,
    IwadFileBrowser,
    FileManager,
    ScreenshotFolderBrowser,
    DemoManager,
    DemoFolderBrowser,
    Warp,
    Levelstat,
    ProtonPicker,
    About,
}
