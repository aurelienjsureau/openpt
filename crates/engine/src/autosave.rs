use crate::io::{Recording, open_session_from, sanitize_name};
use crate::{Engine, EngineError, Result};
use openpt_audio_io::{BitDepth, EncodeOptions, FileFormat};
use openpt_model::{Session, SourceAudio, SourceId};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

const SESSION: &str = "session.openpt";
const ORIGIN: &str = "origin";
const LOCK: &str = "lock";
const RECORDING: &str = "recording.json";
const INTERVAL: Duration = Duration::from_secs(1);
const AUDIO: &str = "Audio Files";
const HISTORY: &str = " History";
pub const KEPT: usize = 10;
const HOURLY_FOR: Duration = Duration::from_secs(86_400);
const KEPT_FOR: Duration = Duration::from_secs(30 * 86_400);
const STOPPED: &str = "the autosave thread stopped";

pub struct Autosaver {
    jobs: Option<Sender<Job>>,
    thread: Option<std::thread::JoinHandle<()>>,
    failure: Arc<Mutex<Option<String>>>,
}

enum Job {
    Write(Arc<Session>, Option<String>, Option<Recording>),
    Keep,
    Close(bool),
    Flush(Sender<std::result::Result<(), String>>),
}

impl Autosaver {
    pub fn new(root: PathBuf) -> Autosaver {
        let (tx, rx) = channel();
        let failure = Arc::new(Mutex::new(None));
        let writer = Writer { root, failure: Arc::clone(&failure), folder: None, pending: None, last: None, written: Ok(()) };
        let thread = std::thread::Builder::new().name("openpt-autosave".into()).spawn(move || writer.run(&rx));
        if let Err(e) = &thread {
            report(&failure, format!("{STOPPED}: {e}"));
        }
        Autosaver { jobs: Some(tx), thread: thread.ok(), failure }
    }

    pub fn write(&self, session: Arc<Session>, origin: Option<String>, recording: Option<Recording>) {
        self.send(Job::Write(session, origin, recording));
    }

    pub fn keep(&self) {
        self.send(Job::Keep);
    }

    pub fn close(&self, keep: bool) {
        self.send(Job::Close(keep));
    }

    pub fn flush(&self) -> Result<()> {
        let (tx, rx) = channel();
        self.send(Job::Flush(tx));
        let done = rx.recv().unwrap_or_else(|_| Err(STOPPED.into()));
        if done.is_err() {
            self.failure();
        }
        done.map_err(EngineError::Io)
    }

    pub fn failure(&self) -> Option<String> {
        self.failure.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    fn send(&self, job: Job) {
        if self.jobs.as_ref().is_none_or(|tx| tx.send(job).is_err()) {
            report(&self.failure, STOPPED.into());
        }
    }
}

impl Drop for Autosaver {
    fn drop(&mut self) {
        drop(self.jobs.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Writer {
    root: PathBuf,
    failure: Arc<Mutex<Option<String>>>,
    folder: Option<Autosave>,
    pending: Option<(Arc<Session>, Option<String>, Option<Recording>)>,
    last: Option<Instant>,
    written: std::result::Result<(), String>,
}

impl Writer {
    fn run(mut self, jobs: &Receiver<Job>) {
        loop {
            let wait = match (&self.pending, self.last) {
                (None, _) => Duration::MAX,
                (Some(_), last) => last.map_or(Duration::ZERO, |t| INTERVAL.saturating_sub(t.elapsed())),
            };
            match jobs.recv_timeout(wait) {
                Ok(Job::Write(session, origin, recording)) => self.pending = Some((session, origin, recording)),
                Ok(Job::Flush(reply)) => {
                    self.write_pending();
                    let _ = reply.send(self.written.clone());
                }
                Ok(Job::Keep) => {
                    self.write_pending();
                    if self.written.is_ok()
                        && let Some(a) = &self.folder
                        && let Err(e) = keep_copy(&self.root, &a.dir)
                    {
                        report(&self.failure, e.to_string());
                    }
                }
                Ok(Job::Close(keep)) => {
                    if keep {
                        self.write_pending();
                    }
                    self.pending = None;
                    self.written = Ok(());
                    if let Some(a) = self.folder.take()
                        && !keep
                    {
                        a.discard();
                    }
                }
                Err(RecvTimeoutError::Timeout) => self.write_pending(),
                Err(RecvTimeoutError::Disconnected) => {
                    self.write_pending();
                    return;
                }
            }
        }
    }

    fn write_pending(&mut self) {
        let Some((session, origin, recording)) = self.pending.take() else { return };
        self.last = Some(Instant::now());
        let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {
            if self.folder.is_none() {
                self.folder = Some(Autosave::create(&self.root, &session.name)?);
            }
            self.folder.as_mut().map_or(Ok(()), |a| a.write(&session, origin.as_deref(), recording.as_ref()))
        }));
        self.written = match written {
            Ok(written) => written.map_err(|e| e.to_string()),
            Err(_) => Err("internal error (see the log)".into()),
        };
        if let Err(e) = &self.written {
            report(&self.failure, e.clone());
        }
    }
}

fn report(failure: &Mutex<Option<String>>, e: String) {
    log::warn!("autosave failed: {e}");
    *failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(e);
}

struct Autosave {
    dir: PathBuf,
    lock: Option<std::fs::File>,
    copies: BTreeMap<SourceId, (Weak<SourceAudio>, String)>,
    next: u64,
    recording: bool,
}

impl Autosave {
    fn create(root: &Path, name: &str) -> Result<Autosave> {
        let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
        let dir = root.join(format!("{} {stamp}-{}", sanitize_name(name), std::process::id()));
        let lock = std::fs::create_dir_all(&dir).and_then(|()| std::fs::File::create(dir.join(LOCK))).map_err(|err| io_error(&dir, err))?;
        lock.try_lock().map_err(|err| EngineError::Io(format!("{}: {err}", dir.display())))?;
        Ok(Autosave { dir, lock: Some(lock), copies: BTreeMap::new(), next: 1, recording: false })
    }

    fn write(&mut self, session: &Session, origin: Option<&str>, recording: Option<&Recording>) -> Result<()> {
        let base = origin.and_then(|p| Path::new(p).parent()).and_then(|p| std::path::absolute(p).ok());
        let audio_dir = self.dir.join(AUDIO);
        let mut s = session.clone();
        let mut copies = BTreeMap::new();
        for src in &mut s.sources {
            let file = if Path::new(&src.path).is_absolute() { Some(PathBuf::from(&src.path)) } else { base.as_ref().map(|b| b.join(&src.path)) };
            let audio = s.pool.get(src.id);
            if let Some(f) = &file
                && (!src.unsaved && f.is_file() || audio.is_none())
            {
                src.path = f.to_string_lossy().into_owned();
                continue;
            }
            let Some(audio) = audio else { continue };
            let name = match self.copies.remove(&src.id) {
                Some((copy, name)) if copy.upgrade().is_some_and(|a| Arc::ptr_eq(&a, audio)) => name,
                _ => {
                    let name = format!("{} {}.wav", sanitize_name(&src.name), self.next);
                    self.next += 1;
                    let opts = EncodeOptions { format: FileFormat::Wav, bit_depth: BitDepth::Float32, dither: false, bwf: None };
                    let bytes = openpt_audio_io::encode(&audio.to_buffer(), &opts).map_err(|err| EngineError::Io(err.to_string()))?;
                    std::fs::create_dir_all(&audio_dir)
                        .and_then(|()| write_synced(&audio_dir.join(&name), &bytes))
                        .map_err(|err| io_error(&audio_dir, err))?;
                    name
                }
            };
            src.path = audio_dir.join(&name).to_string_lossy().into_owned();
            src.unsaved = true;
            copies.insert(src.id, (Arc::downgrade(audio), name));
        }
        let text = s.to_json().map_err(|err| EngineError::Io(err.to_string()))?;
        write_atomically(&self.dir.join(ORIGIN), origin.unwrap_or_default().as_bytes())?;
        write_atomically(&self.dir.join(SESSION), text.as_bytes())?;
        for (_, name) in std::mem::replace(&mut self.copies, copies).into_values() {
            let _ = std::fs::remove_file(audio_dir.join(name));
        }
        if let Some(r) = recording {
            let plan = serde_json::to_string(r).map_err(|err| EngineError::Io(err.to_string()))?;
            write_atomically(&self.dir.join(RECORDING), plan.as_bytes())?;
        } else if self.recording {
            let _ = std::fs::remove_file(self.dir.join(RECORDING));
        }
        self.recording = recording.is_some();
        Ok(())
    }

    fn discard(mut self) {
        drop(self.lock.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Leftover {
    pub dir: PathBuf,
    pub name: String,
    pub origin: Option<String>,
    pub saved: SystemTime,
    pub recording: bool,
}

pub fn leftovers(root: &Path) -> Vec<Leftover> {
    let mut out = Vec::new();
    for dir in std::fs::read_dir(root).into_iter().flatten().flatten().map(|d| d.path()) {
        let Ok(lock) = std::fs::OpenOptions::new().write(true).open(dir.join(LOCK)) else { continue };
        if lock.try_lock().is_err() {
            continue;
        }
        let origin = std::fs::read_to_string(dir.join(ORIGIN)).ok().filter(|o| !o.is_empty());
        let origin_saved = origin.as_ref().and_then(|o| std::fs::metadata(o).and_then(|m| m.modified()).ok());
        let saved = std::fs::metadata(dir.join(SESSION)).and_then(|m| m.modified());
        let recording = dir.join(RECORDING).is_file();
        drop(lock);
        match saved {
            Ok(saved) if recording || origin_saved.is_none_or(|o| saved > o) => {
                let name = session_name(&dir);
                out.push(Leftover { dir, name, origin, saved, recording });
            }
            Ok(_) => set_aside(&dir),
            Err(_) => {
                let _ = std::fs::remove_dir_all(&dir);
            }
        }
    }
    out.sort_by_key(|l| std::cmp::Reverse(l.saved));
    out
}

fn session_name(dir: &Path) -> String {
    let text = std::fs::read_to_string(dir.join(SESSION)).unwrap_or_default();
    let named = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v.get("name")?.as_str().map(str::to_string));
    named.unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

fn history_root(root: &Path) -> PathBuf {
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    root.with_file_name(format!("{name}{HISTORY}"))
}

pub fn history(root: &Path) -> Vec<Leftover> {
    let dirs = std::fs::read_dir(history_root(root)).into_iter().flatten().flatten().map(|d| d.path());
    let mut out: Vec<Leftover> = dirs
        .filter_map(|dir| {
            let saved = std::fs::metadata(dir.join(SESSION)).and_then(|m| m.modified()).ok()?;
            let origin = std::fs::read_to_string(dir.join(ORIGIN)).ok().filter(|o| !o.is_empty());
            let recording = dir.join(RECORDING).is_file();
            let named = dir.file_name()?.to_string_lossy().into_owned();
            let name = named.rsplit_once(' ').map_or(named.as_str(), |(n, _)| n).to_string();
            Some(Leftover { name, dir, origin, saved, recording })
        })
        .collect();
    out.sort_by_key(|l| std::cmp::Reverse(l.saved));
    out
}

fn keep_copy(root: &Path, from: &Path) -> Result<()> {
    let file = from.join(SESSION);
    let saved = match std::fs::metadata(&file).and_then(|m| m.modified()) {
        Ok(saved) => saved,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(io_error(&file, err)),
    };
    let stamp = saved.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis();
    let name = sanitize_name(&session_name(from));
    let dir = history_root(root).join(format!("{name} {stamp}"));
    if dir.join(SESSION).is_file() {
        return Ok(());
    }
    let copied = copy_into(from, &dir).and_then(|()| {
        let f = std::fs::OpenOptions::new().write(true).open(dir.join(SESSION))?;
        f.set_modified(saved)
    });
    if let Err(err) = copied {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(io_error(&dir, err));
    }
    let origin = std::fs::read_to_string(from.join(ORIGIN)).ok().filter(|o| !o.is_empty());
    let (mine, others): (Vec<_>, Vec<_>) = history(root).into_iter().partition(|l| l.name == name && l.origin == origin);
    let now = SystemTime::now();
    let keep = kept_copies(&mine.iter().map(|l| l.saved).collect::<Vec<_>>(), now);
    let outdated = others.iter().filter(|l| now.duration_since(l.saved).is_ok_and(|age| age > KEPT_FOR));
    for l in mine.iter().zip(keep).filter(|(_, keep)| !keep).map(|(l, _)| l).chain(outdated) {
        let _ = std::fs::remove_dir_all(&l.dir);
    }
    Ok(())
}

fn kept_copies(newest_first: &[SystemTime], now: SystemTime) -> Vec<bool> {
    let mut last_hour = None;
    newest_first
        .iter()
        .enumerate()
        .map(|(i, saved)| {
            let age = now.duration_since(*saved).unwrap_or_default();
            let hour = saved.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() / 3600;
            let newest_of_hour = last_hour.replace(hour) != Some(hour);
            age <= KEPT_FOR && (i < KEPT || (newest_of_hour && age <= HOURLY_FOR))
        })
        .collect()
}

fn copy_into(from: &Path, dir: &Path) -> std::io::Result<()> {
    let mut doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(from.join(SESSION))?)?;
    let (old, new) = (from.join(AUDIO), dir.join(AUDIO));
    std::fs::create_dir_all(dir)?;
    for src in doc.get_mut("sources").and_then(serde_json::Value::as_array_mut).into_iter().flatten() {
        let Some(path) = src.get_mut("path") else { continue };
        let Some(audio) = path.as_str().and_then(|p| Path::new(p).strip_prefix(&old).ok()).map(Path::to_path_buf) else { continue };
        std::fs::create_dir_all(&new)?;
        let (a, b) = (old.join(&audio), new.join(&audio));
        if !b.exists() && std::fs::hard_link(&a, &b).is_err() {
            std::fs::copy(&a, &b)?;
        }
        *path = b.to_string_lossy().into_owned().into();
    }
    for file in [ORIGIN, RECORDING] {
        if from.join(file).is_file() {
            std::fs::copy(from.join(file), dir.join(file))?;
        }
    }
    write_synced(&dir.join(SESSION), &serde_json::to_vec(&doc)?)
}

pub fn set_aside(dir: &Path) {
    match dir.parent().map_or(Ok(()), |root| keep_copy(root, dir)) {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => log::warn!("the autosave stays in place: {e}"),
    }
}

pub fn recover(e: &mut Engine, left: &Leftover) -> Result<Vec<String>> {
    let mut r = Engine::default();
    let home = left.origin.as_deref().and_then(|o| Path::new(o).parent());
    let mut missing = open_session_from(&mut r, &left.dir.join(SESSION).to_string_lossy(), home)?;
    let mut s = r.session().clone();
    let unfinished = unfinished_takes(left, &s, &mut missing);
    if let Some(home) = home {
        s.folder = Some(home.to_path_buf());
        for src in s.sources.iter_mut().filter(|src| !src.unsaved) {
            if let Ok(rel) = Path::new(&src.path).strip_prefix(home) {
                src.path = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            }
        }
    }
    e.replace_session(Session::default());
    *e.session_mut() = s;
    e.path = left.origin.clone();
    if let Some((plan, takes)) = unfinished {
        crate::io::place_recording(e, &plan, takes);
    }
    Ok(missing)
}

fn unfinished_takes(left: &Leftover, s: &Session, skipped: &mut Vec<String>) -> Option<(Recording, Vec<(openpt_model::TrackId, PathBuf)>)> {
    let plan: Recording = serde_json::from_str(&std::fs::read_to_string(left.dir.join(RECORDING)).ok()?).ok()?;
    let known: Vec<PathBuf> = s.sources.iter().filter_map(|src| std::fs::canonicalize(&src.path).ok()).collect();
    let folders = take_folders(left);
    let mut takes = Vec::new();
    for t in &plan.takes {
        if std::fs::canonicalize(&t.path).is_ok_and(|p| known.contains(&p)) {
            continue;
        }
        match repair_take(&t.path, &folders, t.channels, plan.rate) {
            Ok(frames) if frames > 0 => takes.push((t.track, t.path.clone())),
            Ok(_) => {}
            Err(err) => {
                log::warn!("recovery skipped the take {}: {err}", t.path.display());
                skipped.push(format!("{}: {err}", t.path.display()));
            }
        }
    }
    Some((plan, takes))
}

fn take_folders(left: &Leftover) -> Vec<PathBuf> {
    let saved = left.origin.as_deref().and_then(|o| Path::new(o).parent()).map(|d| d.join(AUDIO));
    let root = left.dir.parent().map(|root| match root.file_name().and_then(|n| n.to_str()).and_then(|n| n.strip_suffix(HISTORY)) {
        Some(name) => root.with_file_name(name),
        None => root.to_path_buf(),
    });
    let unsaved = root.map(|root| root.join(sanitize_name(&left.name)).join(AUDIO));
    saved.into_iter().chain(unsaved).filter_map(|d| std::fs::canonicalize(d).ok()).collect()
}

fn repair_take(path: &Path, folders: &[PathBuf], channels: usize, rate: u32) -> std::io::Result<u64> {
    let refuse = |why: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, why.to_string());
    if !std::fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(refuse("not a regular file"));
    }
    let folder = path.parent().and_then(|d| std::fs::canonicalize(d).ok());
    if !folder.is_some_and(|d| folders.contains(&d)) {
        return Err(refuse("not in a folder OpenPT records into"));
    }
    let header = |frames| openpt_audio_io::wav_float_header(channels, rate, frames).map_err(std::io::Error::other);
    let expected = header(0)?;
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let mut head = vec![0u8; expected.len()];
    if std::io::Read::read_exact(&mut f, &mut head).is_err() || !is_take_header(&head, &expected) {
        return Err(refuse("not a take OpenPT recorded"));
    }
    let audio = f.metadata()?.len().saturating_sub(expected.len() as u64);
    let frames = audio / (channels.max(1) as u64 * 4);
    std::io::Seek::rewind(&mut f)?;
    f.write_all(&header(frames)?)?;
    f.sync_all()?;
    Ok(frames)
}

fn is_take_header(head: &[u8], expected: &[u8]) -> bool {
    let magic = matches!(head.get(..4), Some(b"RIFF" | b"RF64")) && head.get(8..12) == Some(b"WAVE");
    let fmt = expected.windows(4).position(|w| w == b"fmt ");
    let fmt_len = fmt.and_then(|at| expected.get(at + 4..at + 8)).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes);
    let same_fmt = match (fmt, fmt_len) {
        (Some(at), Some(n)) => {
            let end = at.saturating_add(8).saturating_add(n as usize);
            expected.get(at..end).is_some_and(|chunk| head.get(at..end) == Some(chunk))
        }
        _ => false,
    };
    let data = expected.len().checked_sub(8).and_then(|at| head.get(at..at + 4)) == Some(b"data");
    magic && same_fmt && data
}

pub fn discard(left: &Leftover) {
    let _ = std::fs::remove_dir_all(&left.dir);
}

fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    write_synced(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path)).map_err(|err| {
        let _ = std::fs::remove_file(&tmp);
        io_error(path, err)
    })
}

fn io_error(path: &Path, err: std::io::Error) -> EngineError {
    EngineError::Io(format!("{}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::open_session;
    use openpt_audio_io::AudioBuffer;
    use openpt_model::{ChannelFormat, Clip, TrackKind};
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("openpt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn record(e: &mut Engine, level: f32) {
        let before = e.session_arc();
        let s = e.session_mut();
        let t = match s.tracks.first() {
            Some(t) => t.id,
            None => s.add_track(TrackKind::Audio, ChannelFormat::Mono, None),
        };
        let src =
            crate::io::add_source(s, "Audio 1_01", AudioBuffer { sample_rate: 48_000, channels: vec![vec![level; 4_800]] }, None, FileFormat::Wav);
        let id = s.new_clip_id();
        crate::edit::place_clip(s, t, Clip::audio(id, "Audio 1_01", src, 0, 0, 4_800));
        e.push_undo("Record", before);
    }

    fn levels(e: &Engine) -> Vec<f32> {
        let s = e.session();
        s.sources.iter().map(|src| s.pool.get(src.id).map_or(f32::NAN, |a| a.sample(0, 0))).collect()
    }

    #[test]
    fn saved_audio_is_referenced_and_takes_are_copied_once() {
        let dir = folder("autosave-copies");
        let path = dir.join("Song/Song.openpt");
        let mut e = Engine::default();
        record(&mut e, 0.5);
        crate::io::save_session(&mut e, &path.to_string_lossy()).unwrap();
        record(&mut e, -0.25);
        let mut a = Autosave::create(&dir.join("Autosave"), "Song").unwrap();
        a.write(e.session(), e.path.as_deref(), None).unwrap();
        a.write(e.session(), e.path.as_deref(), None).unwrap();
        assert_eq!(std::fs::read_dir(a.dir.join("Audio Files")).unwrap().count(), 1);
        drop(a);
        let left = leftovers(&dir.join("Autosave"));
        let mut r = Engine::default();
        assert_eq!(recover(&mut r, &left[0]).unwrap(), Vec::<String>::new());
        let paths: Vec<_> = r.session().sources.iter().map(|s| (s.path.starts_with("Audio Files/"), s.unsaved)).collect();
        assert_eq!(paths, [(true, false), (false, true)]);
        assert_eq!(levels(&r), [0.5, -0.25]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_take_recorded_after_undo_gets_its_own_copy() {
        let dir = folder("autosave-undo");
        let mut e = Engine::default();
        record(&mut e, 0.5);
        let mut a = Autosave::create(&dir, "Untitled").unwrap();
        a.write(e.session(), None, None).unwrap();
        e.execute("edit.undo", &json!({})).unwrap();
        record(&mut e, -0.25);
        a.write(e.session(), None, None).unwrap();
        drop(a);
        let mut r = Engine::default();
        recover(&mut r, &leftovers(&dir)[0]).unwrap();
        assert_eq!(levels(&r), [-0.25]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_writer_saves_the_newest_change_and_drops_the_folder_when_done() {
        let root = folder("autosave-writer");
        let w = Autosaver::new(root.clone());
        let mut e = Engine::default();
        for _ in 0..5 {
            record(&mut e, 0.5);
            w.write(e.session_arc(), None, None);
        }
        w.flush().unwrap();
        let file = std::fs::read_dir(&root).unwrap().flatten().map(|d| d.path().join(SESSION)).collect::<Vec<_>>();
        let mut r = Engine::default();
        open_session(&mut r, &file[0].to_string_lossy()).unwrap();
        assert_eq!((file.len(), r.session().sources.len()), (1, 5));
        w.close(false);
        w.flush().unwrap();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        record(&mut e, 0.5);
        w.write(e.session_arc(), None, None);
        drop(w);
        let mut r = Engine::default();
        recover(&mut r, &leftovers(&root)[0]).unwrap();
        assert_eq!(r.session().sources.len(), 6);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_take_still_recording_at_a_crash_is_placed_on_recovery() {
        use crate::io::Take;
        let dir = folder("autosave-take");
        let root = dir.join("Autosave");
        let mut e = Engine::default();
        let track = openpt_model::TrackId(e.execute("track.new", &json!({"name": "Vox", "format": "mono"})).unwrap()["tracks"][0].as_u64().unwrap());
        let take = root.join(sanitize_name(&e.session().name)).join("Audio Files/Vox_01.wav");
        std::fs::create_dir_all(take.parent().unwrap()).unwrap();
        let audio: Vec<u8> = (0..480).flat_map(|i| (i as f32 / 1000.0).to_le_bytes()).collect();
        std::fs::write(&take, [openpt_audio_io::wav_float_header(1, 48_000, 100).unwrap(), audio].concat()).unwrap();
        let plan = Recording { start: 48_000, pass: None, punch: None, rate: 48_000, takes: vec![Take { track, path: take, channels: 1 }], skip: 0 };
        let clips = |e: &Engine| e.session().track(track).unwrap().clips().iter().map(|c| (c.start, c.length)).collect::<Vec<_>>();
        let w = Autosaver::new(root.clone());
        w.write(e.session_arc(), None, Some(plan.clone()));
        drop(w);
        let left = leftovers(&root);
        assert!(left[0].recording);
        let mut r = Engine::default();
        recover(&mut r, &left[0]).unwrap();
        assert_eq!(clips(&r), [(48_000, 480)], "all of the take, its last second included");
        discard(&left[0]);
        let w = Autosaver::new(root.clone());
        w.write(r.session_arc(), None, Some(plan));
        drop(w);
        let mut again = Engine::default();
        recover(&mut again, &leftovers(&root)[0]).unwrap();
        assert_eq!((clips(&again), again.session().sources.len()), (vec![(48_000, 480)], 1), "placed once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovery_never_writes_a_file_that_isnt_a_take_in_a_take_folder() {
        use crate::io::Take;
        let dir = folder("autosave-hostile-take");
        let root = dir.join("Autosave");
        let mut e = Engine::default();
        let track = openpt_model::TrackId(e.execute("track.new", &json!({"name": "Vox", "format": "mono"})).unwrap()["tracks"][0].as_u64().unwrap());
        let takes = root.join(sanitize_name(&e.session().name)).join("Audio Files");
        std::fs::create_dir_all(&takes).unwrap();
        let wav = [openpt_audio_io::wav_float_header(1, 48_000, 0).unwrap(), vec![0; 4_000]].concat();
        let text = b"not audio at all, but long enough to be mistaken for a header if nobody looked at it ......".repeat(4);
        let files =
            [(takes.join("notes.wav"), text.clone()), (dir.join("Elsewhere/Vox_01.wav"), wav.clone()), (takes.join("../Vox_02.wav"), wav.clone())];
        for (path, bytes) in &files {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut paths: Vec<PathBuf> = files.iter().map(|(p, _)| p.clone()).collect();
        #[cfg(unix)]
        {
            let link = takes.join("Vox_03.wav");
            std::os::unix::fs::symlink(&files[1].0, &link).unwrap();
            paths.push(link);
        }
        let plan = Recording {
            start: 0,
            pass: None,
            punch: None,
            rate: 48_000,
            takes: paths.iter().map(|p| Take { track, path: p.clone(), channels: 1 }).collect(),
            skip: 0,
        };
        let w = Autosaver::new(root.clone());
        w.write(e.session_arc(), None, Some(plan));
        drop(w);
        let mut r = Engine::default();
        let skipped = recover(&mut r, &leftovers(&root)[0]).unwrap();
        assert_eq!(skipped.len(), paths.len(), "{skipped:?}");
        assert!(r.session().sources.is_empty());
        for (path, bytes) in &files {
            assert_eq!(&std::fs::read(path).unwrap(), bytes, "{} untouched", path.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unsaved_work_is_offered_once_its_session_closes() {
        let dir = folder("autosave-leftovers");
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        let root = dir.join("Autosave");
        std::fs::create_dir_all(&dir).unwrap();
        let mut e = Engine::default();
        crate::io::save_session(&mut e, &path).unwrap();
        record(&mut e, 0.5);
        let mut a = Autosave::create(&root, "Song").unwrap();
        a.write(e.session(), e.path.as_deref(), None).unwrap();
        assert!(leftovers(&root).is_empty());
        drop(a);
        let left = leftovers(&root);
        assert_eq!((left.len(), left[0].name.as_str(), left[0].origin.as_deref()), (1, "Song", Some(path.as_str())));
        let mut r = Engine::default();
        recover(&mut r, &left[0]).unwrap();
        assert!(r.is_dirty());
        r.execute("session.save", &json!({})).unwrap();
        assert!(leftovers(&root).is_empty());
        assert!(!left[0].dir.exists());
        let mut reopened = Engine::default();
        open_session(&mut reopened, &path).unwrap();
        assert_eq!(levels(&reopened), [0.5]);
        Autosave::create(&root, "Song").unwrap().discard();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_session_recovered_without_its_audio_finds_it_once_it_is_back() {
        let dir = folder("autosave-missing-audio");
        let (root, home) = (dir.join("Autosave"), dir.join("Song"));
        std::fs::create_dir_all(&home).unwrap();
        let path = home.join("Song.openpt").to_string_lossy().into_owned();
        let mut e = Engine::default();
        record(&mut e, 0.5);
        crate::io::save_session(&mut e, &path).unwrap();
        let mut a = Autosave::create(&root, "Song").unwrap();
        a.write(e.session(), e.path.as_deref(), None).unwrap();
        drop(a);
        std::fs::rename(home.join(AUDIO), dir.join("away")).unwrap();
        let left = leftovers(&root);
        let mut r = Engine::default();
        assert_eq!(recover(&mut r, &left[0]).unwrap().len(), 1);
        crate::io::save_session(&mut r, &path).unwrap();
        let _ = std::fs::remove_dir_all(home.join(AUDIO));
        std::fs::rename(dir.join("away"), home.join(AUDIO)).unwrap();
        let mut back = Engine::default();
        assert_eq!(open_session(&mut back, &path).unwrap(), Vec::<String>::new());
        assert_eq!(levels(&back), [0.5]);
        assert!(Path::new(&back.session().sources[0].path).is_relative());
        let lost = root.join("Song 1-2").join(AUDIO).join(Path::new(&back.session().sources[0].path).file_name().unwrap());
        back.session_mut().sources[0].path = lost.to_string_lossy().into_owned();
        std::fs::write(&path, back.session().to_json().unwrap()).unwrap();
        assert_eq!(open_session(&mut back, &path).unwrap(), Vec::<String>::new());
        assert_eq!(levels(&back), [0.5]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn discarded_work_stays_recoverable_with_its_audio() {
        let dir = folder("autosave-set-aside");
        let root = dir.join("Autosave");
        let mut e = Engine::default();
        record(&mut e, 0.5);
        let mut a = Autosave::create(&root, "Song").unwrap();
        a.write(e.session(), None, None).unwrap();
        drop(a);
        set_aside(&leftovers(&root)[0].dir);
        assert!(leftovers(&root).is_empty());
        let kept = history(&root);
        assert_eq!(kept.len(), 1);
        let mut r = Engine::default();
        assert_eq!(recover(&mut r, &kept[0]).unwrap(), Vec::<String>::new());
        assert_eq!(levels(&r), [0.5]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_autosave_per_hour_is_kept_for_a_day_past_the_last_ten() {
        let minutes = |m: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 * 86_400 + m * 60);
        let now = minutes(30 * 60);
        let saved: Vec<SystemTime> = (0..900).map(|i| minutes(30 * 60 - 2 * i)).collect();
        let keep = kept_copies(&saved, now);
        assert!(keep[..KEPT].iter().all(|k| *k));
        let hourly: Vec<u64> = (KEPT as u64..900).filter(|i| keep[*i as usize]).map(|i| 30 * 60 - 2 * i).collect();
        assert_eq!(hourly, (6..29).rev().map(|h| h * 60 + 58).collect::<Vec<u64>>());
    }

    #[test]
    fn the_last_ten_autosaves_of_each_session_are_kept() {
        let dir = folder("autosave-history");
        let root = dir.join("Autosave");
        let other = Autosaver::new(root.clone());
        let mut e = Engine::default();
        e.session_mut().name = "Other".into();
        other.write(e.session_arc(), None, None);
        other.keep();
        other.flush().unwrap();
        let w = Autosaver::new(root.clone());
        let mut e = Engine::default();
        e.session_mut().name = "Song".into();
        for k in 0..13 {
            e.session_mut().edit.zoom.scroll = k;
            w.write(e.session_arc(), None, None);
            w.keep();
            w.flush().unwrap();
            std::thread::sleep(Duration::from_millis(15));
        }
        w.close(false);
        w.flush().unwrap();
        let kept = history(&root);
        let songs: Vec<_> = kept.iter().filter(|l| l.name == "Song").collect();
        assert_eq!((songs.len(), kept.len()), (KEPT, KEPT + 1));
        let scroll = |l: &Leftover| {
            let mut r = Engine::default();
            recover(&mut r, l).unwrap();
            r.session().edit.zoom.scroll
        };
        assert_eq!((scroll(songs[0]), scroll(songs[KEPT - 1])), (12, 3));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
