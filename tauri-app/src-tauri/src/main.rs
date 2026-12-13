#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if cloud_ui_recolour_tool_lib::run_app_update_helper_if_requested() {
        return;
    }
    cloud_ui_recolour_tool_lib::run()
}
