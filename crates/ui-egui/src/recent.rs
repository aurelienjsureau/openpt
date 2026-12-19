use crate::SoundApp;
use serde_json::json;
use std::path::{Path, PathBuf};

pub const MAX_RECENT: usize = 10;
const EXISTS_TTL: f64 = 3.0;

pub(crate) fn same(a: &str, b: &str) -> bool {
    if cfg!(windows) {
        let norm = |s: &str| s.replace('/', "\\").to_lowercase();
        norm(a) == norm(b)
    } else {
        a == b
    }
}

pub fn note(list: &mut Vec<String>, path: &str) -> bool {
    if path.is_empty() || list.first().is_some_and(|p| p == path) {
        return false;
    }
    list.retain(|p| !same(p, path));
    list.insert(0, path.to_string());
    list.truncate(MAX_RECENT);
    true
}

const SESSION_FOLDERS: [&str; 6] = ["Audio Files", "Backups", "Session File Backups", "Video Files", "Bounced Files", "Rendered Files"];
const HIDDEN_FILES: [&str; 3] = ["desktop.ini", "thumbs.db", ".ds_store"];

fn is_session(p: &Path) -> bool {
    p.extension().and_then(|x| x.to_str()).is_some_and(|x| ["openpt", "ptx", "ptxt"].contains(&x.to_ascii_lowercase().as_str()))
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Deletion {
    pub path: String,
    pub folder: Option<PathBuf>,
    pub others: Vec<String>,
    pub whole: bool,
}

impl Deletion {
    pub fn plan(path: &str) -> Deletion {
        let mut plan = Deletion { path: path.to_string(), folder: None, others: Vec::new(), whole: false };
        let file = Path::new(path);
        let Some(dir) = file.parent() else { return plan };
        let named = |p: &Path, stem: bool| {
            let n = if stem { p.file_stem() } else { p.file_name() };
            n.map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default()
        };
        if named(dir, false).is_empty() || named(dir, false) != named(file, true) {
            return plan;
        }
        let Ok(entries) = std::fs::read_dir(dir) else { return plan };
        let mut sessions = 0;
        for p in entries.flatten().map(|e| e.path()) {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if p.is_file() && is_session(&p) {
                sessions += 1;
            } else if p.is_dir() && SESSION_FOLDERS.iter().any(|f| f.eq_ignore_ascii_case(&name))
                || HIDDEN_FILES.contains(&name.to_lowercase().as_str())
            {
            } else {
                plan.others.push(name);
            }
        }
        if sessions == 1 {
            plan.others.sort();
            plan.whole = plan.others.is_empty();
            plan.folder = Some(dir.to_path_buf());
        } else {
            plan.others.clear();
        }
        plan
    }

    pub fn target(&self) -> PathBuf {
        self.folder.clone().filter(|_| self.whole).unwrap_or_else(|| PathBuf::from(&self.path))
    }
}

fn label(path: &str) -> String {
    let p = Path::new(path);
    let name = p.file_stem().and_then(|n| n.to_str()).unwrap_or(path);
    match p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()) {
        Some(folder) => format!("{name}  —  {folder}"),
        None => name.to_string(),
    }
}

impl SoundApp {
    pub(crate) fn note_recent_session(&mut self) {
        if self.engine.path == self.recent_seen {
            return;
        }
        self.recent_seen.clone_from(&self.engine.path);
        if let Some(p) = self.recent_seen.clone()
            && note(&mut self.ui.recent_sessions, &p)
        {
            self.recent_changed = true;
        }
    }

    pub(crate) fn forget_recent(&mut self, path: &str) {
        self.ui.recent_sessions.retain(|p| !same(p, path));
        self.recent_changed = true;
    }

    pub(crate) fn is_open_session(&self, path: &str) -> bool {
        self.engine.path.as_deref().is_some_and(|p| same(p, path))
    }

    pub(crate) fn delete_session(&mut self, plan: &Deletion) -> Result<(), String> {
        if self.is_open_session(&plan.path) {
            return Err(t!("This session is open. Close it first.").into());
        }
        let trash = self.services.trash.as_ref().ok_or_else(|| t!("Deleting isn't available here.").to_string())?;
        let target = plan.target();
        trash(&target).map_err(|e| format!("{}: {e}", target.display()))?;
        log::info!("moved to the recycle bin: {}", target.display());
        self.forget_recent(&plan.path);
        Ok(())
    }

    pub fn take_recent_changed(&mut self) -> bool {
        std::mem::take(&mut self.recent_changed)
    }

    pub(crate) fn recent_exists(&mut self, now: f64) -> Vec<bool> {
        let stale = self.recent_checked.as_ref().is_none_or(|(at, list, _)| now - at > EXISTS_TTL || *list != self.ui.recent_sessions);
        if stale {
            let exists = self.ui.recent_sessions.iter().map(|p| Path::new(p).is_file()).collect();
            self.recent_checked = Some((now, self.ui.recent_sessions.clone(), exists));
        }
        self.recent_checked.as_ref().map(|(_, _, e)| e.clone()).unwrap_or_default()
    }
}

pub fn menu(app: &mut SoundApp, ui: &mut egui::Ui) {
    ui.menu_button(t!("Open Recent"), |ui| {
        if app.ui.recent_sessions.is_empty() {
            ui.add_enabled(false, egui::Button::new(t!("No Recent Sessions")));
            return;
        }
        let now = ui.ctx().input(|i| i.time);
        let exists = app.recent_exists(now);
        let mut open = None;
        for (i, path) in app.ui.recent_sessions.iter().enumerate() {
            let here = exists.get(i).copied().unwrap_or(true);
            let text = if here { label(path) } else { format!("{}  (missing)", label(path)) };
            let r = ui.add_enabled(here, egui::Button::new(text)).on_hover_text(path.as_str()).on_disabled_hover_text(format!("{path}\nnot found"));
            if r.clicked() {
                open = Some(path.clone());
            }
        }
        ui.separator();
        if ui.button(t!("Clear Recent")).clicked() {
            app.ui.recent_sessions.clear();
            app.recent_changed = true;
            ui.close();
        }
        if let Some(path) = open {
            ui.close();
            if let Err(e) = crate::dialogs::run_or_ask(app, "session.open", json!({"path": path})) {
                log::warn!("{path}: {e}");
                app.ui.status = format!("Could not open {path}: {e}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_without_duplicates_and_capped() {
        let mut l = Vec::new();
        assert!(note(&mut l, "a.openpt"));
        assert!(note(&mut l, "b.openpt"));
        assert!(!note(&mut l, "b.openpt"), "already at the front");
        assert!(note(&mut l, "a.openpt"));
        assert_eq!(l, ["a.openpt", "b.openpt"]);
        for i in 0..20 {
            note(&mut l, &format!("{i}.openpt"));
        }
        assert_eq!(l.len(), MAX_RECENT);
        assert_eq!(l.first().map(String::as_str), Some("19.openpt"));
        assert!(!note(&mut l, ""), "an empty path is never recorded");
    }

    fn session_folder(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("openpt-delete-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("Mix");
        std::fs::create_dir_all(dir.join("Audio Files")).unwrap();
        std::fs::write(dir.join("Mix.openpt"), "{}").unwrap();
        (root, dir)
    }

    #[test]
    fn a_folder_is_only_offered_when_it_belongs_to_the_session() {
        let (root, dir) = session_folder("plan");
        let file = dir.join("Mix.openpt").to_string_lossy().into_owned();
        assert_eq!(Deletion::plan(&file).target(), dir);

        std::fs::write(dir.join("Final.mp3"), "x").unwrap();
        let p = Deletion::plan(&file);
        assert_eq!((p.target(), p.folder.is_some()), (PathBuf::from(&file), true));
        assert_eq!(p.others, ["Final.mp3"]);

        std::fs::write(dir.join("Mix 2.openpt"), "{}").unwrap();
        assert_eq!(Deletion::plan(&file).folder, None, "another session uses the same audio");

        let loose = root.join("Loose.openpt");
        std::fs::write(&loose, "{}").unwrap();
        assert_eq!(Deletion::plan(&loose.to_string_lossy()).folder, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn deleting_goes_through_the_trash_and_never_takes_the_open_session() {
        let (root, dir) = session_folder("run");
        let file = dir.join("Mix.openpt").to_string_lossy().into_owned();
        let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = std::rc::Rc::clone(&sent);
        let trash = move |p: &Path| {
            log.borrow_mut().push(p.to_path_buf());
            if log.borrow().len() == 1 { Err("in use".to_string()) } else { Ok(()) }
        };
        let services = crate::Services { trash: Some(Box::new(trash)), ..Default::default() };
        let mut app = SoundApp::new(openpt_engine::Engine::default(), None, services);
        app.ui.recent_sessions = vec![file.clone(), "other.openpt".into()];
        let plan = Deletion::plan(&file);

        app.engine.path = Some(file.clone());
        assert!(app.delete_session(&plan).is_err());
        assert!(sent.borrow().is_empty());

        app.engine.path = None;
        assert!(app.delete_session(&plan).is_err());
        assert_eq!(app.ui.recent_sessions.len(), 2, "a failed delete keeps the entry");
        app.delete_session(&plan).unwrap();
        assert_eq!(*sent.borrow(), [dir.clone(), dir]);
        assert_eq!(app.ui.recent_sessions, ["other.openpt"]);
        assert!(app.take_recent_changed());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn windows_paths_match_regardless_of_case_and_separator() {
        let mut l = vec![r"C:\Songs\Mix.openpt".to_string()];
        note(&mut l, "c:/songs/mix.openpt");
        assert_eq!(l.len(), if cfg!(windows) { 1 } else { 2 });
    }

    #[test]
    fn label_names_the_session_and_its_folder() {
        assert_eq!(label("/x/on the mob/on the mob.openpt"), "on the mob  —  on the mob");
        assert_eq!(label("solo.openpt"), "solo");
    }

    #[test]
    fn older_ui_json_without_the_list_still_loads() {
        let ui: crate::UiState = serde_json::from_str("{}").unwrap();
        assert!(ui.recent_sessions.is_empty());
    }
}
