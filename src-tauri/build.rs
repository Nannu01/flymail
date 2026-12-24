fn main() {
    // IPC allowlist: only these app commands can be invoked, and each must also be granted
    // in `capabilities/default.json` (see docs/SECURITY.md §6).
    let manifest = tauri_build::AppManifest::new().commands(&[
        "app_info",
        "frontend_ready",
        "get_settings",
        "save_settings",
        "update_info",
        "save_update_token",
        "remove_update_token",
        "check_for_update",
        "install_update",
        "list_accounts",
        "list_folders",
        "list_threads",
        "category_counts",
        "get_thread",
        "get_message_body",
        "show_remote_images",
        "sync_status",
        "sync_now",
        "save_attachment",
        "save_all_attachments",
        "set_thread_category",
        "list_category_rules",
        "delete_category_rule",
        "search_mail",
        "preview_attachment",
        "list_images_allowed",
        "remove_images_allowed",
        "google_client_info",
        "save_google_client",
        "connect_google",
        "cancel_google_auth",
        "update_account",
        "remove_account",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to run tauri-build");
}
