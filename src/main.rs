mod index;
mod search;
mod viewer;
mod watcher;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

use rfd::FileDialog;
use slint::{SharedString, VecModel};

slint::include_modules!();

fn main() -> anyhow::Result<()> {
    let app = FastFind::new()?;
    app.set_theme_dark(true);

    let engine = Arc::new(Mutex::new(index::IndexEngine::open()?));
    let workspace = Arc::new(Mutex::new(None::<PathBuf>));
    let expanded = Arc::new(Mutex::new(HashSet::<String>::new()));
    let search_cancel = Arc::new(Mutex::new(0_u64));
    let search_options = Arc::new(Mutex::new(search::SearchOptions::default()));
    let watcher_state = Arc::new(Mutex::new(None::<notify::RecommendedWatcher>));

    let weak = app.as_weak();
    let engine_open = engine.clone();
    let workspace_open = workspace.clone();
    let watcher_open = watcher_state.clone();
    app.on_open_folder(move || {
        if let Some(folder) = FileDialog::new()
            .set_title("Open Project Folder")
            .pick_folder()
        {
            let weak = weak.clone();
            let mut engine = engine_open.lock().unwrap();
            if let Err(error) = engine.open_workspace(&folder) {
                let _ = weak.upgrade_in_event_loop(move |app| {
                    app.set_status(SharedString::from(format!("Index error: {error}")));
                });
                return;
            }
            let summary = engine.summary();
            drop(engine);
            *workspace_open.lock().unwrap() = Some(folder.clone());

            let (event_tx, event_rx) = std::sync::mpsc::channel();
            if let Ok(watcher) = watcher::watch(&folder, event_tx) {
                *watcher_open.lock().unwrap() = Some(watcher);
            }
            let engine_events = engine_open.clone();
            let folder_events = folder.clone();
            std::thread::spawn(move || {
                while event_rx.recv().is_ok() {
                    if let Ok(mut engine) = engine_events.lock() {
                        let _ = engine.open_workspace(&folder_events);
                    }
                }
            });

            let _ = weak.upgrade_in_event_loop(move |app| {
                app.set_workspace_label(SharedString::from(folder.display().to_string()));
                app.set_index_status(SharedString::from(format!(
                    "Indexed {} files",
                    summary.files
                )));
                app.set_status(SharedString::from("Workspace ready"));
                app.set_match_count(0);
                app.set_file_count(0);
            });
        }
    });

    let app_weak = app.as_weak();
    let engine_search = engine.clone();
    let workspace_search = workspace.clone();
    let expanded_search = expanded.clone();
    let cancel_search = search_cancel.clone();
    let options_search = search_options.clone();
    app.on_search_changed(move |query| {
        let mut cancel = cancel_search.lock().unwrap();
        *cancel = cancel.wrapping_add(1);
        let ticket = *cancel;
        drop(cancel);

        let app_weak = app_weak.clone();
        let engine = engine_search.clone();
        let workspace = workspace_search.clone();
        let expanded = expanded_search.clone();
        let cancel_thread = cancel_search.clone();
        let options_thread = options_search.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let query_text = query.to_string();
            if query_text.trim().is_empty() {
                let _ = app_weak.upgrade_in_event_loop(|app| {
                    app.set_results(VecModel::from_slice(&[]).into());
                    app.set_match_count(0);
                    app.set_file_count(0);
                    app.set_status(SharedString::from("Ready"));
                });
                return;
            }

            let root = workspace.lock().unwrap().clone();
            let options = options_thread.lock().unwrap().clone();
            let engine = engine.lock().unwrap();
            let mut batched = Vec::new();
            let total_matches: usize;
            let file_count: usize;
            let result = engine.search(&query_text, &options, root.as_deref(), |batch| {
                if *cancel_thread.lock().unwrap() != ticket {
                    return false;
                }
                batched.extend(batch);
                true
            });

            if let Ok(groups) = result {
                total_matches = groups.iter().map(|g| g.matches.len()).sum();
                file_count = groups.len();
                let expanded = expanded.lock().unwrap();
                let mut rows: Vec<ResultRow> = Vec::new();
                for group in &groups {
                    let relative = root
                        .as_deref()
                        .and_then(|r| group.path.strip_prefix(r).ok())
                        .unwrap_or(&group.path)
                        .to_string_lossy()
                        .to_string();
                    let key = group.path.to_string_lossy().to_string();
                    rows.push(ResultRow {
                        kind: SharedString::from("file"),
                        file_name: SharedString::from(
                            group
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .as_ref(),
                        ),
                        relative_path: SharedString::from(relative),
                        line_number: 0,
                        text: SharedString::from(format!("{} matches", group.matches.len())),
                        absolute_path: SharedString::from(group.path.to_string_lossy().as_ref()),
                    });
                    if expanded.is_empty() || expanded.contains(&key) {
                        for mat in &group.matches {
                            rows.push(ResultRow {
                                kind: SharedString::from("match"),
                                file_name: SharedString::new(),
                                relative_path: SharedString::new(),
                                line_number: mat.line as i32,
                                text: SharedString::from(&mat.text),
                                absolute_path: SharedString::from(
                                    group.path.to_string_lossy().as_ref(),
                                ),
                            });
                        }
                    }
                }
                drop(expanded);
                let duration = started.elapsed();
                let _ = app_weak.upgrade_in_event_loop(move |app| {
                    app.set_results(VecModel::from_slice(&rows).into());
                    app.set_match_count(total_matches as i32);
                    app.set_file_count(file_count as i32);
                    app.set_search_duration(SharedString::from(format!(
                        "{:.0} ms",
                        duration.as_secs_f64() * 1000.0
                    )));
                    app.set_status(SharedString::from(format!(
                        "{} matches in {} files",
                        total_matches, file_count
                    )));
                });
            }
        });
    });

    let app_weak = app.as_weak();
    app.on_result_clicked(move |row| {
        let path = PathBuf::from(row.absolute_path.to_string());
        let line = row.line_number.max(1);
        let app_weak = app_weak.clone();
        std::thread::spawn(move || {
            let content = match viewer::load_file(&path) {
                Ok(content) => content,
                Err(error) => format!("Unable to open file: {error}"),
            };
            let _ = app_weak.upgrade_in_event_loop(move |app| {
                app.set_viewer_path(SharedString::from(path.to_string_lossy().as_ref()));
                app.set_viewer_line(line);
                app.set_viewer_text(SharedString::from(content));
            });
        });
    });

    let options_case = search_options.clone();
    app.on_case_sensitive_changed(move |enabled| {
        options_case.lock().unwrap().case_sensitive = enabled;
    });
    let options_word = search_options.clone();
    app.on_whole_word_changed(move |enabled| {
        options_word.lock().unwrap().whole_word = enabled;
    });
    let options_regex = search_options.clone();
    app.on_regex_changed(move |enabled| {
        options_regex.lock().unwrap().regex = enabled;
    });

    app.on_copy_path({
        let app_weak = app.as_weak();
        move || {
            if let Some(app) = app_weak.upgrade() {
                if let Ok(mut clipboard) = arboard::Clipboard::new() {
                    let _ = clipboard.set_text(app.get_viewer_path().to_string());
                    app.set_status(SharedString::from("Absolute path copied"));
                }
            }
        }
    });
    app.on_open_external({
        let app_weak = app.as_weak();
        move || {
            if let Some(app) = app_weak.upgrade() {
                let path = app.get_viewer_path().to_string();
                if let Err(error) = open::that(&path) {
                    app.set_status(SharedString::from(format!("Could not open file: {error}")));
                }
            }
        }
    });
    app.on_reveal_file({
        let app_weak = app.as_weak();
        move || {
            if let Some(app) = app_weak.upgrade() {
                let path = app.get_viewer_path().to_string();
                if path != "Select a matching line" {
                    #[cfg(target_os = "windows")]
                    let command = std::process::Command::new("explorer")
                        .arg("/select,")
                        .arg(&path)
                        .spawn();
                    #[cfg(target_os = "macos")]
                    let command = std::process::Command::new("open")
                        .arg("-R")
                        .arg(&path)
                        .spawn();
                    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
                    let command = std::process::Command::new("xdg-open")
                        .arg(Path::new(&path).parent().unwrap_or(Path::new(".")))
                        .spawn();
                    if let Err(error) = command {
                        app.set_status(SharedString::from(format!(
                            "Could not reveal file: {error}"
                        )));
                    }
                }
            }
        }
    });
    app.on_open_settings({
        let app_weak = app.as_weak();
        move || {
            if let Some(app) = app_weak.upgrade() {
                app.set_status(SharedString::from(
                    "Settings: 5 MB file limit · 2 search workers",
                ));
            }
        }
    });

    app.run()?;
    Ok(())
}
