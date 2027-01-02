mod apicatalog;
mod appupdate;
mod assoc;
mod catalog;
mod collections;
mod commands;
mod curseforge;
mod curseforgecatalog;
mod deployer;
mod deps;
mod developer;
mod downloads;
mod error;
mod filechoice;
mod existing;
mod instances;
mod larian;
mod library;
mod links;
mod loaders;
mod loadorder;
mod locale;
mod loot;
mod modpack;
mod nexus;
mod nexuscatalog;
mod package;
mod processes;
mod repo;
mod separators;
mod service;
mod shellopen;
mod state;
mod steam;
mod theme;
mod tooldl;
mod updates;
mod workshop;

use std::sync::Arc;

use modwake_storage::AppDirs;
use tauri::Manager;

use state::AppState;

pub fn run() {
    tauri::Builder::default()
        // A second Modwake (started by an nxm://, modrinth:// or
        // curseforge:// link) hands its link to this
        // one and quits; the deep-link plugin delivers the link.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            // The deep-link plugin should deliver the link too; handling the
            // arguments here makes sure it arrives. `links::handle` ignores
            // a link it saw a moment ago.
            if let Some(state) = app.try_state::<Arc<AppState>>() {
                for arg in args.iter().filter(|arg| links::is_link(arg)) {
                    links::handle(&state, arg);
                }
                assoc::handle_args(&state, &args);
            }
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dirs =
                AppDirs::default_location().ok_or("could not locate the user data directory")?;
            std::fs::create_dir_all(dirs.root())?;
            app.asset_protocol_scope()
                .allow_directory(dirs.root(), true)?;

            let state = Arc::new(AppState::load(dirs)?);
            let _ = state.app.set(app.handle().clone());
            instances::prepare(&state);
            deployer::start(Arc::clone(&state));
            tooldl::ensure_all(&state);
            repo::auto_scan(&state);
            updates::start(&state);
            appupdate::start(&state);
            {
                use tauri_plugin_deep_link::DeepLinkExt;
                let opened = Arc::clone(&state);
                app.deep_link().on_open_url(move |event| {
                    for url in event.urls() {
                        links::handle(&opened, url.as_str());
                    }
                });
                if let Ok(Some(urls)) = app.deep_link().get_current() {
                    // Started by a link: give the window time to load, so it
                    // shows what happens with the link.
                    let started = Arc::clone(&state);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(3));
                        for url in urls {
                            links::handle(&started, url.as_str());
                        }
                    });
                }
                let (nxm, modrinth, curseforge) = {
                    let settings = state.settings();
                    (
                        settings.handle_nxm,
                        settings.handle_modrinth,
                        settings.handle_curseforge,
                    )
                };
                if nxm {
                    let _ = nexus::register(&state, true);
                }
                if modrinth {
                    let _ = links::register(&state, "modrinth", true);
                }
                if curseforge {
                    let _ = curseforge::register(&state, true);
                }
            }
            links::keep_registered(&state);
            assoc::refresh(&state);
            // Started by a double click on a file: the window asks for it
            // when it is ready.
            assoc::handle_args(&state, &std::env::args().collect::<Vec<_>>());
            app.manage(state);
            // The window asks to be shown once it has something to show. If
            // that never happens, a window with a problem beats none.
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(6));
                commands::settings::reveal(&handle);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::games::list_games,
            commands::games::game_help,
            commands::games::set_game_path,
            commands::games::reset_game_path,
            commands::games::open_folder,
            commands::games::open_url,
            commands::games::open_app_folder,
            commands::games::check_launch,
            commands::games::launch_game,
            commands::games::game_run_state,
            commands::games::stop_game,
            commands::games::game_details,
            commands::games::set_game_launcher,
            commands::games::set_custom_launcher,
            commands::games::set_instance_options,
            commands::games::set_game_args,
            commands::games::set_conflict_policy,
            commands::games::set_permission,
            commands::games::set_ini_tweak,
            commands::games::set_game_choice,
            commands::games::set_plugin_options,
            commands::games::set_file_association,
            commands::mods::list_mods,
            commands::mods::set_mod_enabled,
            commands::mods::set_mods_enabled,
            commands::mods::reorder_mods,
            commands::mods::list_conflicts,
            commands::mods::install_mod,
            commands::mods::install_package,
            commands::mods::export_package,
            commands::mods::take_opened_files,
            commands::mods::complete_choice,
            commands::mods::cancel_choice,
            commands::mods::reinstall_mod,
            commands::mods::complete_fomod,
            commands::mods::cancel_fomod,
            commands::mods::remove_mod,
            commands::mods::resolve_existing,
            commands::mods::remove_mods,
            commands::mods::open_mod_folder,
            commands::mods::mod_properties,
            commands::mods::set_mod_meta,
            commands::mods::scan_mods,
            commands::mods::import_mods,
            commands::mods::deploy_now,
            commands::mods::check_updates,
            commands::mods::dependency_report,
            commands::mods::collection_status,
            commands::mods::start_collection,
            commands::mods::stop_collection,
            commands::mods::dismiss_collection,
            commands::mods::ignore_dependency,
            commands::mods::redownload_mod,
            commands::mods::deploy_status,
            commands::mods::deploy_queue,
            commands::catalog::catalog_info,
            commands::catalog::catalog_empty_sites,
            commands::catalog::catalog_search,
            commands::catalog::catalog_game_versions,
            commands::catalog::catalog_categories,
            commands::catalog::catalog_project,
            commands::catalog::catalog_versions,
            commands::catalog::catalog_updates,
            commands::catalog::catalog_download,
            commands::catalog::install_modpack,
            commands::catalog::is_modpack,
            commands::instances::list_instances,
            commands::instances::switch_instance,
            commands::instances::add_instance,
            commands::instances::create_instance,
            commands::instances::duplicate_instance,
            commands::instances::remove_instance,
            commands::instances::rename_instance,
            commands::instances::edit_instance,
            commands::instances::open_instance_folder,
            commands::loaders::list_loaders,
            commands::loaders::list_game_versions,
            commands::loaders::list_loader_versions,
            commands::loaders::install_loader,
            commands::loaders::installed_loader,
            commands::loaders::remove_loader,
            commands::instances::get_separators,
            commands::instances::save_separators,
            commands::developer::steam_search,
            commands::developer::steam_import,
            commands::settings::curseforge_check,
            commands::settings::steam_check,
            commands::catalog::list_downloads,
            commands::catalog::clear_downloads,
            commands::catalog::pause_download,
            commands::catalog::resume_download,
            commands::catalog::cancel_download,
            commands::loadorder::load_order,
            commands::loadorder::save_load_order,
            commands::loadorder::suggest_load_order,
            commands::profiles::list_profiles,
            commands::profiles::create_profile,
            commands::profiles::switch_profile,
            commands::profiles::rename_profile,
            commands::profiles::delete_profile,
            commands::profiles::duplicate_profile,
            commands::profiles::set_profile_order,
            commands::profiles::list_restore_points,
            commands::profiles::restore_point,
            commands::tools::list_tools,
            commands::tools::offer_tools,
            commands::tools::launch_tool,
            commands::tools::download_tool,
            commands::tools::set_tool_enabled,
            commands::tools::remove_tool,
            commands::tools::open_tool_page,
            commands::repo::repo_games,
            commands::repo::repo_install,
            commands::repo::repo_scan,
            commands::repo::remove_game,
            commands::settings::show_window,
            commands::settings::get_settings,
            commands::settings::save_settings,
            commands::settings::nexus_account,
            commands::settings::app_version,
            commands::settings::app_update_status,
            commands::settings::check_app_update,
            commands::settings::install_app_update,
            commands::locales::list_locales,
            commands::locales::load_locale,
            commands::themes::list_themes,
            commands::themes::load_theme,
            commands::developer::dev_list,
            commands::developer::dev_create,
            commands::developer::dev_read,
            commands::developer::dev_check,
            commands::developer::dev_save,
            commands::developer::dev_set_image,
            commands::developer::dev_remove_file,
            commands::developer::dev_read_text,
            commands::developer::dev_write_text,
            commands::developer::dev_export,
            commands::developer::dev_delete,
            commands::developer::dev_open_folder,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run the Modwake application");
}
