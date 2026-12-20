const COMMANDS: &[&str] = &[
    "sync_schedule",
    "cancel_schedule",
    "consume_pending_actions",
    "get_capabilities",
    "request_permissions",
];

fn main() {
    let mut builder = tauri_plugin::Builder::new(COMMANDS);
    if std::path::Path::new("android").exists() {
        builder = builder.android_path("android");
    }
    if std::path::Path::new("ios").exists() {
        builder = builder.ios_path("ios");
    }
    builder.build();
}
