use crate::{Engine, EngineError, Result};
use openpt_audio_io::{AudioBuffer, EncodeOptions, FileFormat};
use openpt_midi::MidiTake;
use openpt_model::{AutoParam, BusId, ChannelFormat, Clip, ClipContent, Session, Source, SourceAudio, SourceId, TrackId, TrackKind};
use openpt_time::{Range, Samples};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const MAX_IMPORT_SAMPLES: usize = 1 << 30;

pub(crate) fn at_rate(mut buf: AudioBuffer, rate: u32, limit: usize) -> Option<AudioBuffer> {
    let from = buf.sample_rate.max(1);
    if buf.frames() as f64 * buf.num_channels() as f64 * f64::from(rate) / f64::from(from) > limit as f64 {
        return None;
    }
    if from != rate {
        buf.channels = openpt_dsp::offline::resample(&buf.channels, from, rate);
        buf.sample_rate = rate;
    }
    Some(buf)
}

pub fn read_file(path: impl AsRef<Path>) -> Result<Vec<u8>> {
    let path = path.as_ref();
    crate::file_access::check_read(path).map_err(EngineError::Io)?;
    let err = |err: std::io::Error| EngineError::Io(format!("{}: {err}", path.display()));
    if !std::fs::metadata(path).map_err(err)?.is_file() {
        return Err(EngineError::Io(format!("{}: not a regular file", path.display())));
    }
    std::fs::read(path).map_err(err)
}

pub fn read_text(path: impl AsRef<Path>) -> Result<String> {
    let path = path.as_ref();
    String::from_utf8(read_file(path)?).map_err(|err| EngineError::Io(format!("{}: {err}", path.display())))
}

pub fn modified_secs(path: impl AsRef<Path>) -> u64 {
    let path = path.as_ref();
    if crate::file_access::check_read(path).is_err() {
        return 0;
    }
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
}

pub fn file_found(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    crate::file_access::check_read(path).is_ok() && path.is_file()
}

pub(crate) fn make_dir(dir: impl AsRef<Path>) -> Result<()> {
    let dir = dir.as_ref();
    crate::file_access::check_write(dir).map_err(EngineError::Io)?;
    std::fs::create_dir_all(dir).map_err(|err| EngineError::Io(format!("{}: {err}", dir.display())))
}

pub(crate) fn write_path(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> Result<()> {
    let path = path.as_ref();
    crate::file_access::check_write(path).map_err(EngineError::Io)?;
    std::fs::write(path, bytes).map_err(|err| EngineError::Io(format!("{}: {err}", path.display())))
}

fn unique_audio_rel(s: &Session, stem: &str) -> String {
    let stem = sanitize_name(stem);
    let (plain, prefix) = (format!("Audio Files/{stem}.wav"), format!("Audio Files/{stem}-"));
    let used: std::collections::HashSet<u64> = s
        .sources
        .iter()
        .filter_map(|src| {
            if src.path == plain {
                return Some(1);
            }
            let n = src.path.strip_prefix(&prefix)?.strip_suffix(".wav")?;
            n.parse().ok().filter(|i: &u64| *i > 1 && i.to_string() == n)
        })
        .collect();
    match (1..).find(|i| !used.contains(i)) {
        Some(n) if n > 1 => format!("{prefix}{n}.wav"),
        _ => plain,
    }
}

pub fn add_source(s: &mut Session, name: &str, mut buf: AudioBuffer, path: Option<&str>, format: FileFormat) -> SourceId {
    let sr = s.sample_rate.hz();
    if buf.sample_rate != sr && buf.sample_rate > 0 {
        buf.channels = openpt_dsp::offline::resample(&buf.channels, buf.sample_rate, sr);
        buf.sample_rate = sr;
    }
    add_source_audio(s, name, Arc::new(SourceAudio::new(buf)), path, format)
}

fn add_source_audio(s: &mut Session, name: &str, audio: Arc<SourceAudio>, path: Option<&str>, format: FileFormat) -> SourceId {
    let sr = s.sample_rate.hz();
    let id = SourceId(s.alloc());
    let stem = Path::new(name).file_stem().and_then(|x| x.to_str()).unwrap_or(name).to_string();
    let stored = match path {
        Some(p) => p.to_string(),
        None => unique_audio_rel(s, &stem),
    };
    s.sources.push(Source {
        id,
        name: stem.clone(),
        path: stored,
        channels: u16::try_from(audio.num_channels()).unwrap_or(u16::MAX),
        frames: audio.frames() as u64,
        sample_rate: sr,
        format,
        time_reference: 0,
        unsaved: true,
        field: None,
    });
    s.pool.insert(id, audio);
    id
}

fn stamp_at_rate(stamp: u64, file_rate: u32, session_rate: u32) -> u64 {
    if file_rate == 0 || file_rate == session_rate {
        return stamp;
    }
    let (from, to) = (u128::from(file_rate), u128::from(session_rate));
    u64::try_from((u128::from(stamp) * to + from / 2) / from).unwrap_or(u64::MAX)
}

pub fn import_audio_bytes(e: &mut Engine, name: &str, bytes: &[u8], path: Option<&str>, target: Option<TrackId>, at: Samples) -> Result<Value> {
    let prepared = prepare_audio(name, bytes, path, e.session().sample_rate.hz())?;
    place_prepared(e, prepared, target, at)
}

pub struct PreparedAudio {
    pub name: String,
    path: Option<String>,
    format: FileFormat,
    file_rate: u32,
    time_reference: Option<u64>,
    field: Option<openpt_audio_io::FieldInfo>,
    audio: Arc<SourceAudio>,
}

pub fn prepare_import(path: &str, session_rate: u32) -> Result<PreparedAudio> {
    let bytes = read_file(path)?;
    let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("Audio").to_string();
    prepare_audio(&name, &bytes, Some(path), session_rate)
}

fn prepare_audio(name: &str, bytes: &[u8], path: Option<&str>, session_rate: u32) -> Result<PreparedAudio> {
    let ext = Path::new(name).extension().and_then(|x| x.to_str()).map(str::to_ascii_lowercase);
    let (info, buf) = openpt_audio_io::decode(bytes, ext.as_deref()).map_err(|err| EngineError::Io(format!("{name}: {err}")))?;
    let buf = at_rate(buf, session_rate, MAX_IMPORT_SAMPLES).ok_or_else(|| EngineError::Io(format!("{name}: file is too large to import")))?;
    if buf.frames() == 0 {
        return Err(EngineError::Io(format!("{name}: no audio")));
    }
    Ok(PreparedAudio {
        name: name.to_string(),
        path: path.map(str::to_string),
        format: info.format,
        file_rate: info.sample_rate,
        time_reference: info.bwf.map(|b| b.time_reference),
        field: openpt_audio_io::field_info(bytes),
        audio: match path {
            Some(p) => crate::audio_cache::store(Path::new(p), session_rate, Arc::new(SourceAudio::new(buf))),
            None => Arc::new(SourceAudio::new(buf)),
        },
    })
}

pub fn place_prepared(e: &mut Engine, p: PreparedAudio, target: Option<TrackId>, at: Samples) -> Result<Value> {
    let name = p.name.as_str();
    let session_rate = e.session().sample_rate.hz();
    if p.audio.sample_rate() != session_rate {
        return Err(EngineError::Io(format!("{name}: the session sample rate changed during the import")));
    }
    let channels = p.audio.num_channels();
    let s = e.session_mut();
    let src = add_source_audio(s, name, p.audio, p.path.as_deref(), p.format);
    if let Some(sx) = s.sources.last_mut() {
        sx.field = p.field.clone();
    }
    if let (Some(stamp), Some(sx)) = (p.time_reference, s.sources.last_mut()) {
        sx.time_reference = stamp_at_rate(stamp, p.file_rate, session_rate);
    }
    let frames = s.source(src).map_or(0, |x| i64::try_from(x.frames).unwrap_or(0));
    let track = match target {
        Some(t) => t,
        None => {
            let stem = Path::new(name).file_stem().and_then(|x| x.to_str()).unwrap_or("Audio").to_string();
            s.add_track(TrackKind::Audio, ChannelFormat::for_channels(channels), Some(&stem))
        }
    };
    let cid = s.new_clip_id();
    let stem = s.source(src).map(|x| x.name.clone()).unwrap_or_default();
    crate::edit::place_clip(s, track, Clip::audio(cid, stem, src, 0, at, frames));
    Ok(json!({"track": track, "clip": cid, "source": src, "frames": frames, "channels": channels}))
}

pub fn load_sampler_bytes(e: &mut Engine, track: TrackId, name: &str, bytes: &[u8]) -> Result<Value> {
    let before = e.session_arc();
    let r = crate::cmd::sampler::attach(e, track, name, bytes, None, Vec::new())?;
    e.push_undo("Load Sampler Sample", before);
    Ok(r)
}

pub fn import_video_bytes(e: &mut Engine, path: &str, bytes: Vec<u8>, at: Samples) -> Result<Value> {
    let stem = Path::new(path).file_stem().and_then(|n| n.to_str()).unwrap_or("Video").to_string();
    let ext = Path::new(path).extension().and_then(|x| x.to_str()).unwrap_or("mp4").to_ascii_lowercase();
    let bytes: Arc<[u8]> = bytes.into();
    let movie = openpt_video::Movie::open(Arc::clone(&bytes)).map(|m| m.info().clone());
    let audio_name = format!("{stem} audio.{}", if ext == "mov" { "mp4" } else { ext.as_str() });
    let audio = import_audio_bytes(e, &audio_name, &bytes, Some(path), None, at);
    let info = match (movie, &audio) {
        (Ok(info), _) => info,
        (Err(verr), Ok(a)) => {
            e.message(format!("{stem}: imported the audio; no picture ({verr})"));
            return Ok(json!({"audio": a, "video": Value::Null, "video_error": verr.to_string()}));
        }
        (Err(verr), Err(aerr)) => return Err(EngineError::Io(format!("{path}: {verr}; no usable audio stream ({aerr})"))),
    };
    let abs = std::fs::canonicalize(path).map_or_else(|_| path.to_string(), |p| p.to_string_lossy().into_owned());
    let s = e.session_mut();
    let sr = s.sample_rate.as_f64();
    let len = (info.duration * sr).round();
    let len = if len.is_finite() { (len as Samples).clamp(1, sr as Samples * 3600 * 48) } else { 1 };
    let vid = SourceId(s.alloc());
    s.videos.push(openpt_model::VideoSource {
        id: vid,
        name: Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("movie").to_string(),
        path: abs,
        width: info.width,
        height: info.height,
        frame_rate: info.frame_rate,
        duration: info.duration,
        codec: info.codec.clone(),
    });
    let range = Range::new(at, at.saturating_add(len));
    let track = match s.tracks.iter().find(|t| t.kind == TrackKind::Video) {
        Some(t) if !t.clips().iter().any(|c| c.range().overlaps(&range)) => t.id,
        _ => {
            let id = s.add_track(TrackKind::Video, ChannelFormat::Mono, Some(&stem));
            if let Some(i) = s.track_index(id) {
                let t = s.tracks.remove(i);
                s.tracks.insert(0, t);
            }
            id
        }
    };
    let cid = s.new_clip_id();
    crate::edit::place_clip(s, track, Clip::video(cid, stem.clone(), vid, 0, at, len));
    if !info.decodable {
        e.message(format!("{stem}: {} pictures cannot be shown yet; the Video track shows the clip only", info.codec_detail));
    }
    if let Err(err) = &audio {
        e.message(format!("{stem}: no usable audio stream ({err})"));
    }
    Ok(json!({
        "video": {"track": track, "clip": cid, "source": vid, "length": len, "info": info},
        "audio": audio.as_ref().ok(),
        "audio_error": audio.as_ref().err().map(ToString::to_string),
    }))
}

pub fn relink_videos(s: &mut Session, session_dir: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    for v in &mut s.videos {
        let p = if Path::new(&v.path).is_absolute() { PathBuf::from(&v.path) } else { session_dir.join(&v.path) };
        if file_found(&p) {
            continue;
        }
        let name = Path::new(&v.path).file_name().map(PathBuf::from).unwrap_or_default();
        let near = [session_dir.join(&name), session_dir.join("Video Files").join(&name)]
            .into_iter()
            .find(|c| !name.as_os_str().is_empty() && file_found(c));
        match near {
            Some(c) => v.path = c.to_string_lossy().into_owned(),
            None => missing.push(format!("{} (video)", p.display())),
        }
    }
    missing
}

const MAX_MIDI_METERS: usize = 10_000;

pub fn import_midi_bytes(e: &mut Engine, bytes: &[u8], at: Samples, tempo_map: bool) -> Result<Vec<TrackId>> {
    let smf = openpt_midi::read_smf(bytes).map_err(|err| EngineError::Io(err.to_string()))?;
    let s = e.session_mut();
    if tempo_map {
        if smf.meters.len() > MAX_MIDI_METERS {
            return Err(EngineError::Io(format!("MIDI file: more than {MAX_MIDI_METERS} meter changes")));
        }
        if !smf.tempos.is_empty() || !smf.meters.is_empty() {
            let keep = s.tempo.clone();
            s.tempo = openpt_time::TempoMap::default();
            if smf.tempos.is_empty() {
                let _ = s.tempo.set_tempo(0, keep.tempo_at_tick(0));
            }
            if smf.meters.is_empty() {
                let m = keep.meter_at_tick(0);
                let _ = s.tempo.set_meter(0, m.numerator, m.denominator);
            }
        }
        for (tick, bpm) in &smf.tempos {
            let _ = s.tempo.set_tempo(*tick, *bpm);
        }
        for (tick, n, d) in &smf.meters {
            let _ = s.tempo.set_meter(*tick, u32::from(*n), u32::from(*d));
        }
    }
    let base_tick = s.tempo.samples_to_ticks(at, s.sample_rate);
    let mut out = Vec::new();
    for (i, tr) in smf.tracks.iter().enumerate() {
        if tr.sequence.notes.is_empty() {
            continue;
        }
        let mut name = if tr.name.trim().is_empty() { format!("MIDI {}", i + 1) } else { tr.name.clone() };
        openpt_model::truncate_chars(&mut name, openpt_model::MAX_NAME_CHARS);
        let id = s.add_track(TrackKind::Instrument, ChannelFormat::Stereo, Some(&name));
        let drums = tr.sequence.notes.iter().all(|n| n.channel == 9);
        if let Some(t) = s.track_mut(id) {
            t.instrument = Some(openpt_model::Insert::new(if drums { "drum_synth" } else { "subtractive_synth" }));
        }
        let end_tick = base_tick.saturating_add(tr.sequence.end_tick().max(1));
        let len = s.tempo.tick_to_samples(end_tick, s.sample_rate).saturating_sub(at);
        if len > s.sample_rate.samples(86_400.0) {
            return Err(EngineError::Io(format!("MIDI track {}: longer than 24 hours", i + 1)));
        }
        let cid = s.new_clip_id();
        crate::edit::place_clip(s, id, Clip::midi(cid, name, at, len.max(1), tr.sequence.clone()));
        out.push(id);
    }
    Ok(out)
}

pub fn export_midi(e: &Engine, only: Option<&[TrackId]>) -> Result<Vec<u8>> {
    let s = e.session();
    let mut smf = openpt_midi::Smf {
        format: 1,
        tracks: Vec::new(),
        tempos: s.tempo.tempos().iter().map(|t| (t.tick, t.bpm)).collect(),
        meters: s.tempo.meters().iter().map(|m| (m.tick, u8::try_from(m.numerator).unwrap_or(4), u8::try_from(m.denominator).unwrap_or(4))).collect(),
        markers: s.markers.iter().map(|m| (s.tempo.samples_to_ticks(m.start, s.sample_rate), m.name.clone())).collect(),
        key_sigs: Vec::new(),
    };
    let chosen: Vec<_> = s.tracks.iter().filter(|t| t.kind.is_midi() && only.is_none_or(|ids| ids.contains(&t.id))).collect();
    if only.is_some() && chosen.is_empty() {
        return Err(EngineError::BadParams("file.export_midi".into(), "none of the requested tracks hold MIDI".into()));
    }
    for t in chosen {
        let mut seq = openpt_midi::Sequence::default();
        for c in t.clips() {
            if let ClipContent::Midi { sequence } = &c.content {
                let base = s.tempo.samples_to_ticks(c.start, s.sample_rate);
                for n in &sequence.notes {
                    let mut n = *n;
                    n.start = n.start.saturating_add(base);
                    seq.notes.push(n);
                }
                for ev in &sequence.ctrls {
                    let mut ev = *ev;
                    ev.tick = ev.tick.saturating_add(base);
                    seq.ctrls.push(ev);
                }
            }
        }
        seq.sort();
        smf.tracks.push(openpt_midi::SmfTrack { name: t.name.clone(), sequence: seq });
    }
    openpt_midi::write_smf(&smf).map_err(|err| EngineError::Io(err.to_string()))
}

pub struct Bounce {
    session: Arc<Session>,
    path: PathBuf,
    part: PathBuf,
    range: Range,
    bus: Option<BusId>,
    fold: Option<ChannelFormat>,
    normalize: bool,
    measuring: bool,
    render: openpt_mix::RangeRender,
    block: Vec<Vec<f32>>,
    done: usize,
    gain: f32,
    peak: f32,
    meter: openpt_dsp::meter::LoudnessMeter,
    enc: Option<openpt_audio_io::FileEncoder<Out>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounced {
    pub bytes: u64,
    pub peak_db: f32,
    pub lufs: f32,
    pub true_peak_db: f32,
}

impl Bounce {
    pub fn new(
        s: Arc<Session>,
        path: &Path,
        r: Range,
        opts: &EncodeOptions,
        bus: Option<BusId>,
        normalize: bool,
        fold_stereo: bool,
    ) -> Result<Bounce> {
        if r.len() > s.sample_rate.samples(MAX_BOUNCE_SECS) {
            return Err(EngineError::BadParams("file.bounce_mix".into(), "bounces are limited to 4 hours".into()));
        }
        let (fmt, channels, fold) = bounce_layout(&s, bus, fold_stereo);
        let name = path.file_name().map_or_else(|| "bounce".into(), |n| n.to_string_lossy().into_owned());
        let part = path.with_file_name(format!("{name}.part"));
        crate::file_access::check_write(path).map_err(EngineError::Io)?;
        crate::file_access::check_write(&part).map_err(EngineError::Io)?;
        let enc = (|| -> std::result::Result<_, openpt_audio_io::AudioError> {
            let enc = openpt_audio_io::FileEncoder::new(Out::create(&part)?, opts, channels, s.sample_rate.hz(), Some(fmt.channel_mask()))?;
            enc.check_room(u64::try_from(r.len()).unwrap_or(0))?;
            Ok(enc)
        })()
        .map_err(|err| {
            let _ = std::fs::remove_file(&part);
            EngineError::Io(format!("{}: {err}", path.display()))
        })?;
        let render = openpt_mix::RangeRender::new(&s, bus, r, 1024);
        let meter = openpt_dsp::meter::LoudnessMeter::new(s.sample_rate.as_f64() as f32, channels);
        Ok(Bounce {
            session: s,
            path: path.to_path_buf(),
            part,
            range: r,
            bus,
            fold,
            normalize,
            measuring: normalize,
            render,
            block: Vec::new(),
            done: 0,
            gain: 1.0,
            peak: 0.0,
            meter,
            enc: Some(enc),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn range(&self) -> Range {
        self.range
    }

    pub fn use_engine(&mut self, eng: Box<openpt_mix::MixEngine>) {
        self.render = openpt_mix::RangeRender::with_engine(eng, &self.session, self.bus, self.range);
    }

    pub fn take_engine(&mut self) -> Box<openpt_mix::MixEngine> {
        self.render.take_engine()
    }

    pub fn progress(&self) -> f32 {
        let pass = (self.done as f64 / self.range.len().max(1) as f64).min(1.0) as f32;
        match (self.normalize, self.measuring) {
            (false, _) => pass,
            (true, true) => pass / 2.0,
            (true, false) => 0.5 + pass / 2.0,
        }
    }

    pub fn step(&mut self, mut more: impl FnMut() -> bool) -> Result<Option<Bounced>> {
        loop {
            match self.render.next_block(&self.session) {
                Some((chunk, n)) => {
                    fill(&mut self.block, chunk, n, self.fold, self.gain);
                    self.done += n;
                    self.peak = self.peak.max(openpt_dsp::offline::peak(&self.block));
                    if !self.measuring {
                        self.meter.process(&self.block, n);
                        if let Some(enc) = &mut self.enc {
                            enc.write(&self.block, n).map_err(|err| EngineError::Io(format!("{}: {err}", self.path.display())))?;
                        }
                    }
                }
                None if self.measuring => {
                    self.gain = if self.peak > 0.0 { openpt_dsp::db_to_gain(-0.1) / self.peak } else { 1.0 };
                    self.peak = 0.0;
                    self.done = 0;
                    self.measuring = false;
                    self.render.restart();
                }
                None => return self.finish().map(Some),
            }
            if !more() {
                return Ok(None);
            }
        }
    }

    pub fn run(mut self) -> Result<Bounced> {
        loop {
            if let Some(done) = self.step(|| true)? {
                return Ok(done);
            }
        }
    }

    fn finish(&mut self) -> Result<Bounced> {
        let bytes = match self.enc.take() {
            Some(enc) => enc.finish().map_err(|err| EngineError::Io(format!("{}: {err}", self.path.display())))?.complete(&self.part, &self.path)?,
            None => 0,
        };
        Ok(Bounced { bytes, peak_db: openpt_dsp::gain_to_db(self.peak), lufs: self.meter.integrated_lufs(), true_peak_db: self.meter.true_peak_db() })
    }
}

impl Drop for Bounce {
    fn drop(&mut self) {
        drop(self.enc.take());
        let _ = std::fs::remove_file(&self.part);
    }
}

enum Out {
    File(std::io::BufWriter<std::fs::File>),
    Memory(std::io::Cursor<Vec<u8>>),
}

impl Out {
    fn create(part: &Path) -> std::io::Result<Out> {
        if cfg!(target_arch = "wasm32") {
            return Ok(Out::Memory(std::io::Cursor::new(Vec::new())));
        }
        Ok(Out::File(std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(part)?)))
    }

    fn complete(self, part: &Path, path: &Path) -> Result<u64> {
        match self {
            Out::File(out) => {
                let mut len = 0;
                let synced = out.into_inner().map_err(std::io::IntoInnerError::into_error).and_then(|f| {
                    f.sync_all()?;
                    len = f.metadata()?.len();
                    Ok(())
                });
                replace_with(part, path, synced).map(|()| len)
            }
            Out::Memory(m) => {
                let bytes = m.into_inner();
                write_file(&path.to_string_lossy(), &bytes)?;
                Ok(bytes.len() as u64)
            }
        }
    }
}

impl std::io::Write for Out {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Out::File(f) => f.write(buf),
            Out::Memory(m) => {
                let end = usize::try_from(m.position()).unwrap_or(usize::MAX).saturating_add(buf.len());
                let v = m.get_mut();
                v.try_reserve(end.saturating_sub(v.len())).map_err(|_| std::io::ErrorKind::OutOfMemory)?;
                m.write(buf)
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Out::File(f) => f.flush(),
            Out::Memory(_) => Ok(()),
        }
    }
}

impl std::io::Seek for Out {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Out::File(f) => f.seek(pos),
            Out::Memory(m) => m.seek(pos),
        }
    }
}

const MAX_BOUNCE_SECS: f64 = 4.0 * 3600.0;

fn bounce_layout(s: &Session, bus: Option<BusId>, fold_stereo: bool) -> (ChannelFormat, usize, Option<ChannelFormat>) {
    let nch = openpt_mix::source_channels(s, bus);
    let fmt = match bus {
        Some(id) => s.bus(id).map_or(ChannelFormat::Stereo, |b| b.format),
        None if nch <= 2 => ChannelFormat::Stereo,
        None => s.main_format(),
    };
    if fold_stereo && nch > 2 { (ChannelFormat::Stereo, 2, Some(fmt)) } else { (fmt, nch, None) }
}

fn fill(block: &mut Vec<Vec<f32>>, chunk: &[Vec<f32>], n: usize, fold: Option<ChannelFormat>, gain: f32) {
    let folded = fold.map(|from| openpt_mix::fold_down_stereo(from, chunk));
    let src = folded.as_deref().unwrap_or(chunk);
    block.resize_with(src.len(), Vec::new);
    for (d, c) in block.iter_mut().zip(src) {
        d.clear();
        d.extend(c.iter().take(n).map(|v| v * gain));
    }
}

pub fn bounce_stems(e: &Engine, dir: &str, r: Range, opts: &EncodeOptions) -> Result<Vec<String>> {
    bounce_stems_with(e, dir, r, opts, false, None)
}

pub fn bounce_stems_with(e: &Engine, dir: &str, r: Range, opts: &EncodeOptions, fold_stereo: bool, only: Option<&[TrackId]>) -> Result<Vec<String>> {
    let s = e.session();
    if r.len() > s.sample_rate.samples(MAX_BOUNCE_SECS) {
        return Err(EngineError::BadParams("file.bounce_stems".into(), "bounces are limited to 4 hours".into()));
    }
    make_dir(dir)?;
    let ext = match opts.format {
        FileFormat::Aiff => "aif",
        FileFormat::Flac => "flac",
        _ => "wav",
    };
    let mut out = Vec::new();
    let stems: Vec<(TrackId, String)> = s
        .tracks
        .iter()
        .filter(|t| match only {
            Some(ids) => ids.contains(&t.id) && !t.inactive && t.kind != TrackKind::Master,
            None => matches!(t.kind, TrackKind::Audio | TrackKind::Instrument | TrackKind::Midi) && !t.inactive && !t.mixer.mute,
        })
        .map(|t| (t.id, t.name.clone()))
        .collect();
    for (id, name) in stems {
        let mut solo = s.clone();
        for t in &mut solo.tracks {
            t.mixer.solo = t.id == id;
            if t.id == id {
                t.mixer.mute = false;
            }
        }
        let path = Path::new(dir).join(format!("{} - {}.{ext}", sanitize_name(&s.name), sanitize_name(&name)));
        Bounce::new(Arc::new(solo), &path, r, opts, None, false, fold_stereo)?.run()?;
        out.push(path.to_string_lossy().into_owned());
    }
    Ok(out)
}

pub fn bounded_to_track(s: &Session, t: TrackId, r: Range) -> Range {
    let Some(tr) = s.track(t) else { return Range::point(r.start) };
    let end = tr.clips().iter().map(Clip::end).max().unwrap_or(0).saturating_add(s.sample_rate.samples(1.0));
    let start = r.start.max(0).min(end);
    Range::new(start, r.end.min(end).max(start))
}

pub fn transients_in(s: &Session, t: TrackId, r: Range, sens: f32) -> Vec<Samples> {
    let r = if r.is_empty() { Range::new(0, s.content_end()) } else { r };
    let r = bounded_to_track(s, t, r);
    let audio = openpt_mix::render_clips(s, t, r);
    openpt_dsp::offline::detect_transients(&audio, s.sample_rate.as_f64() as f32, sens).into_iter().map(|i| r.start + i as i64).collect()
}

pub fn strip_silence(s: &mut Session, t: TrackId, r: Range, thr: f32, min_len: Samples, pre: Samples, post: Samples) -> Result<usize> {
    let r = bounded_to_track(s, t, r);
    let keep = non_silent(s, t, r, thr, min_len, pre, post)?;
    let mut cut_points = vec![r.start];
    for (a, b) in &keep {
        cut_points.push(*a);
        cut_points.push(*b);
    }
    cut_points.push(r.end);
    for p in &cut_points {
        crate::edit::separate_at(s, t, *p);
    }
    let mut gaps = Vec::new();
    let mut prev = r.start;
    for (a, b) in &keep {
        if *a > prev {
            gaps.push(Range::new(prev, *a));
        }
        prev = *b;
    }
    if prev < r.end {
        gaps.push(Range::new(prev, r.end));
    }
    if let Some(pl) = s.track_mut(t).and_then(|x| x.playlist_mut()) {
        pl.clips.retain(|c| !gaps.iter().any(|g| c.start >= g.start && c.end() <= g.end));
    }
    Ok(keep.len())
}

const STRIP_WINDOW_SAMPLES: usize = 1 << 24;

fn non_silent(s: &Session, t: TrackId, r: Range, thr: f32, min_len: Samples, pre: Samples, post: Samples) -> Result<Vec<(Samples, Samples)>> {
    let Some(tr) = s.track(t) else { return Ok(Vec::new()) };
    let mut clips: Vec<Range> = tr.clips().iter().filter(|c| c.is_audio() && !c.muted).filter_map(|c| c.range().intersect(&r)).collect();
    clips.sort_by_key(|x| x.start);
    let mut spans: Vec<Range> = Vec::new();
    for x in clips {
        match spans.last_mut() {
            Some(last) if x.start <= last.end => last.end = last.end.max(x.end),
            _ => spans.push(x),
        }
    }
    if spans.iter().map(Range::len).fold(0, i64::saturating_add) > s.sample_rate.samples(86_400.0) {
        return Err(EngineError::BadParams("edit.strip_silence".into(), format!("`{}` has more than a day of clips to scan", tr.name)));
    }
    let window = i64::try_from(STRIP_WINDOW_SAMPLES / tr.channels().max(1)).unwrap_or(i64::MAX);
    let len = |n: Samples| u64::try_from(n).unwrap_or(0);
    let mut scan = openpt_dsp::offline::SilenceScan::new(thr, len(min_len));
    let mut at = r.start;
    for x in spans {
        scan.skip(len(x.start - at));
        at = x.start;
        while at < x.end {
            let end = at.saturating_add(window).min(x.end);
            scan.push(&openpt_mix::render_clips(s, t, Range::new(at, end)));
            at = end;
        }
    }
    scan.skip(len(r.end - at));
    Ok(scan.finish(len(pre), len(post)).into_iter().map(|(a, b)| (r.start.saturating_add_unsigned(a), r.start.saturating_add_unsigned(b))).collect())
}

pub fn consolidate(e: &mut Engine, cmd: &str, t: TrackId, r: Range) -> Result<bool> {
    let s = e.session();
    let Some(tr) = s.track(t).filter(|tr| tr.kind.has_playlist() && !tr.kind.is_midi()) else { return Ok(false) };
    let start = r.start.max(0);
    let len = r.end.saturating_sub(start);
    if len <= 0 {
        return Ok(false);
    }
    let max = openpt_mix::MAX_RENDER_SAMPLES / tr.channels().max(1);
    if usize::try_from(len).map_or(true, |n| n > max) {
        let secs = max as f64 / s.sample_rate.as_f64();
        return Err(crate::cmd::bad(cmd, format!("selection is too long to consolidate on `{}` (at most {secs:.0} s)", tr.name)));
    }
    let r = Range::new(start, start + len);
    let audio = openpt_mix::render_clips(s, t, r);
    if audio.iter().any(|ch| ch.len() as i64 != len) {
        return Err(EngineError::Internal(cmd.to_string(), "consolidate rendered the wrong length".into()));
    }
    let name = format!("{}_consolidated", tr.name);
    let buf = AudioBuffer { sample_rate: s.sample_rate.hz(), channels: audio };
    let s = e.session_mut();
    let src = add_source(s, &name, buf, None, FileFormat::Wav);
    crate::edit::clear_range(s, t, r, false);
    let cid = s.new_clip_id();
    crate::edit::place_clip(s, t, Clip::audio(cid, name, src, 0, r.start, r.len()));
    Ok(true)
}

pub fn render_limit(channels: usize) -> usize {
    openpt_mix::MAX_RENDER_SAMPLES / channels.max(1)
}

pub fn refuse_longer(s: &Session, cmd: &str, name: &str, verb: &str, len: Samples, max: usize) -> Result<()> {
    if len <= Samples::try_from(max).unwrap_or(Samples::MAX) {
        return Ok(());
    }
    let secs = max as f64 / s.sample_rate.as_f64();
    Err(crate::cmd::bad(cmd, format!("`{name}` is too long to {verb} (at most {secs:.0} s)")))
}

pub fn render_clip_gain(e: &mut Engine, cmd: &str, id: openpt_model::ClipId) -> Result<bool> {
    let s = e.session();
    let Some((t, c)) = s.find_clip(id).map(|(t, c)| (t, c.clone())) else { return Ok(false) };
    if !c.is_audio() {
        return Ok(false);
    }
    refuse_longer(s, cmd, &c.name, "render", c.length, render_limit(s.track(t).map_or(1, |x| x.channels())))?;
    let mut c2 = c.clone();
    c2.fade_in = Default::default();
    c2.fade_out = Default::default();
    let mut tmp = s.clone();
    if let Some(pl) = tmp.track_mut(t).and_then(|x| x.playlist_mut()) {
        pl.clips = vec![c2];
    }
    let audio = openpt_mix::render_clips(&tmp, t, c.range());
    let buf = AudioBuffer { sample_rate: s.sample_rate.hz(), channels: audio };
    let s = e.session_mut();
    let src = add_source(s, &format!("{}_gain", c.name), buf, None, FileFormat::Wav);
    if let Some(cl) = s.find_clip_mut(id) {
        cl.content = ClipContent::Audio { source: src, offset: 0 };
        cl.gain_db = 0.0;
        cl.gain_env.clear();
        cl.stretch = 1.0;
    }
    Ok(true)
}

pub fn commit_range(s: &Session, t: TrackId) -> Option<Range> {
    let tr = s.track(t)?;
    if !tr.kind.is_audio_path() || tr.kind == TrackKind::Master {
        return None;
    }
    let feeding = openpt_mix::feeding_tracks(s, t);
    let end = std::iter::once(t).chain(feeding).filter_map(|x| s.track(x)).flat_map(|x| x.clips().iter().map(Clip::end)).max().unwrap_or(0);
    (end > 0).then(|| Range::new(0, end + s.sample_rate.samples(2.0)))
}

pub fn commit_track(e: &mut Engine, t: TrackId) -> Result<Option<TrackId>> {
    let s = e.session();
    let Some(range) = commit_range(s, t) else { return Ok(None) };
    let Some(tr) = s.track(t) else { return Ok(None) };
    refuse_longer(s, "track.commit", &tr.name, "commit", range.len(), render_limit(tr.channels().max(2)))?;
    let audio = openpt_mix::render_track_pre_fader(s, t, range);
    Ok(place_commit(e, t, range, audio))
}

pub fn commit_captured(e: &mut Engine, captured: Vec<(TrackId, Vec<Vec<f32>>)>) -> Vec<TrackId> {
    let before = e.session_arc();
    let mut out = Vec::new();
    for (t, mut audio) in captured {
        let Some(range) = commit_range(e.session(), t) else { continue };
        let len = usize::try_from(range.len()).unwrap_or(0);
        audio.iter_mut().for_each(|c| c.resize(len, 0.0));
        out.extend(place_commit(e, t, range, audio));
    }
    e.push_undo("Commit", before);
    out
}

fn place_commit(e: &mut Engine, t: TrackId, range: Range, audio: Vec<Vec<f32>>) -> Option<TrackId> {
    let s = e.session();
    let (name, mixer, lanes, folder) = s.track(t).map(|tr| (format!("{}.cm", tr.name), tr.mixer.clone(), tr.automation.clone(), tr.folder))?;
    let fmt = ChannelFormat::for_channels(audio.len().clamp(1, 2));
    let buf = AudioBuffer { sample_rate: s.sample_rate.hz(), channels: audio };
    let s = e.session_mut();
    let src = add_source(s, &name, buf, None, FileFormat::Wav);
    let nt = s.add_track(TrackKind::Audio, fmt, Some(&name));
    if let Some(new_idx) = s.track_index(nt) {
        let tr = s.tracks.remove(new_idx);
        let at = s.track_index(t).map_or(s.tracks.len(), |i| i + 1);
        s.tracks.insert(at, tr);
    }
    let cid = s.new_clip_id();
    if let Some(ntr) = s.track_mut(nt) {
        ntr.folder = folder;
        ntr.mixer.volume_db = mixer.volume_db;
        ntr.mixer.output = mixer.output.clone();
        ntr.mixer.sends = mixer.sends.clone();
        let same_pan = ntr.mixer.pan.len() == mixer.pan.len();
        if same_pan {
            ntr.mixer.pan = mixer.pan.clone();
            ntr.mixer.surround = mixer.surround;
        }
        ntr.mixer.mute = mixer.mute;
        ntr.mixer.automation_mode = mixer.automation_mode;
        ntr.automation = lanes
            .into_iter()
            .filter(|l| !matches!(l.param, AutoParam::Plugin { .. }) && (same_pan || !matches!(l.param, AutoParam::Pan(_))))
            .collect();
        if let Some(pl) = ntr.playlist_mut() {
            pl.clips.push(Clip::audio(cid, name, src, 0, 0, range.len()));
        }
    }
    if let Some(old) = s.track_mut(t) {
        old.inactive = true;
        old.hidden = true;
    }
    Some(nt)
}

pub fn freeze_track(e: &mut Engine, t: TrackId) -> Result<bool> {
    let s = e.session();
    let Some(range) = commit_range(s, t) else { return Ok(false) };
    let Some(tr) = s.track(t) else { return Ok(false) };
    if tr.is_frozen() {
        return Ok(false);
    }
    if let Some(ins) = tr.instrument.as_ref().filter(|i| i.multi_out)
        && s.tracks.iter().any(|a| matches!(a.mixer.input, openpt_model::Route::Bus(b) if ins.outputs.contains(&b)) && !a.is_frozen() && !a.inactive)
    {
        return Err(EngineError::BadParams(
            "track.freeze".into(),
            format!("{}: its multiple outputs feed Aux tracks; freeze those Aux tracks with it (or first)", tr.name),
        ));
    }
    refuse_longer(s, "track.freeze", &tr.name, "freeze", range.len(), render_limit(tr.channels().max(2)))?;
    let audio = openpt_mix::render_track_pre_fader(s, t, range);
    place_freeze(e, t, range, audio);
    Ok(true)
}

pub fn freeze_captured(e: &mut Engine, captured: Vec<(TrackId, Vec<Vec<f32>>)>) -> usize {
    let before = e.session_arc();
    let mut n = 0;
    for (t, mut audio) in captured {
        let Some(range) = commit_range(e.session(), t) else { continue };
        let len = usize::try_from(range.len()).unwrap_or(0);
        audio.iter_mut().for_each(|c| c.resize(len, 0.0));
        n += usize::from(place_freeze(e, t, range, audio));
    }
    e.push_undo("Freeze", before);
    n
}

fn place_freeze(e: &mut Engine, t: TrackId, range: Range, audio: Vec<Vec<f32>>) -> bool {
    let Some(name) = e.session().track(t).map(|tr| format!("{}.frz", tr.name)) else { return false };
    let buf = AudioBuffer { sample_rate: e.session().sample_rate.hz(), channels: audio };
    let s = e.session_mut();
    let src = add_source(s, &name, buf, None, FileFormat::Wav);
    let cid = s.new_clip_id();
    let Some(tr) = s.track_mut(t) else { return false };
    tr.freeze = Some(Clip::audio(cid, name, src, 0, 0, range.len()));
    tr.frozen = true;
    true
}

pub fn unfreeze_track(e: &mut Engine, t: TrackId) {
    if let Some(tr) = e.session_mut().track_mut(t) {
        tr.frozen = false;
        tr.freeze = None;
    }
}

pub fn export_clips(e: &Engine, ids: &[openpt_model::ClipId], dir: &str) -> Result<usize> {
    let s = e.session();
    make_dir(dir)?;
    let mut n = 0;
    for id in ids {
        let Some((t, c)) = s.find_clip(*id) else { continue };
        let audio = openpt_mix::render_clips(s, t, c.range());
        let buf = AudioBuffer { sample_rate: s.sample_rate.hz(), channels: audio };
        let bytes = openpt_audio_io::encode(&buf, &EncodeOptions::default()).map_err(|err| EngineError::Io(err.to_string()))?;
        let stem = sanitize_name(&c.name);
        let mut path = Path::new(dir).join(format!("{stem}.wav"));
        let mut k = 2u32;
        while path.exists() {
            path = Path::new(dir).join(format!("{stem}-{k}.wav"));
            k = k.saturating_add(1);
            if k > 10_000 {
                return Err(EngineError::Io(format!("{dir}: too many files named {stem}")));
            }
        }
        write_path(&path, bytes)?;
        n += 1;
    }
    Ok(n)
}

pub fn sanitize_name(n: &str) -> String {
    let s: String = n.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.') { c } else { '_' }).collect();
    let s = s.trim().trim_start_matches('.').to_string();
    if s.is_empty() { "untitled".into() } else { s.chars().take(100).collect() }
}

pub fn save_session(e: &mut Engine, path: &str) -> Result<usize> {
    if cfg!(target_arch = "wasm32") {
        return save_session_bundle(e, path);
    }
    let (fresh, written, p) = write_session(e.session(), path, false)?;
    *e.session_mut() = fresh;
    e.path = Some(p.to_string_lossy().into_owned());
    e.mark_clean();
    Ok(written)
}

pub fn save_copy(e: &Engine, path: &str) -> Result<usize> {
    write_session(e.session(), path, true).map(|(_, n, _)| n)
}

pub fn save_session_copy(e: &Engine, path: &str) -> Result<usize> {
    write_session(e.session(), path, false).map(|(_, n, _)| n)
}

pub(crate) fn ara_edits() -> Vec<(String, String)> {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    {
        openpt_vst3_host::ara_store_documents().into_iter().map(|(k, bytes)| (k, openpt_model::b64::encode(&bytes))).collect()
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        Vec::new()
    }
}

pub(crate) fn merge_ara_edits(s: &mut Session, edits: Vec<(String, String)>) {
    for (k, text) in edits {
        match s.ara_archives.iter_mut().find(|(f, _)| *f == k) {
            Some(e) => e.1 = text,
            None => s.ara_archives.push((k, text)),
        }
    }
}

fn write_session(session: &Session, path: &str, overwrite: bool) -> Result<(Session, usize, PathBuf)> {
    use std::collections::{HashMap, HashSet};
    let p = session_file(path);
    crate::file_access::check_write(&p).map_err(EngineError::Io)?;
    let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
    let audio_dir = dir.join("Audio Files");
    let mut s = session.clone();
    let from = s.folder.clone();
    merge_ara_edits(&mut s, ara_edits());
    let same_dir = from.as_deref().is_some_and(|f| same_path(f, &dir));
    let mut written = 0;
    let shared_paths: Vec<bool> = {
        let mut audio_by_path: HashMap<&str, HashSet<Option<*const SourceAudio>>> = HashMap::new();
        for src in &s.sources {
            audio_by_path.entry(&src.path).or_default().insert(s.pool.get(src.id).map(Arc::as_ptr));
        }
        s.sources.iter().map(|src| audio_by_path.get(src.path.as_str()).is_some_and(|a| a.len() > 1)).collect()
    };
    let mut files: HashMap<*const SourceAudio, String> = HashMap::new();
    for (i, src) in s.sources.iter_mut().enumerate() {
        if !same_dir
            && s.pool.get(src.id).is_none()
            && Path::new(&src.path).is_relative()
            && let Some(f) = &from
        {
            src.path = f.join(&src.path).to_string_lossy().into_owned();
        }
        let exists_rel = same_dir && !Path::new(&src.path).is_absolute() && dir.join(&src.path).exists();
        let shared = shared_paths.get(i).copied().unwrap_or(false);
        if exists_rel && !src.unsaved && !shared {
            continue;
        }
        let in_folder = Path::new(&src.path).strip_prefix(&audio_dir).ok().and_then(Path::to_str).map(str::to_string);
        if let Some(f) = in_folder.filter(|_| !src.unsaved && Path::new(&src.path).is_file()) {
            src.path = format!("Audio Files/{f}");
            continue;
        }
        let Some(audio) = s.pool.get(src.id) else { continue };
        if let Some(path) = files.get(&Arc::as_ptr(audio)) {
            src.path.clone_from(path);
            src.unsaved = false;
            src.format = FileFormat::Wav;
            continue;
        }
        make_dir(&audio_dir)?;
        let mut stem = sanitize_name(&src.name);
        if overwrite {
            stem = format!("{stem}_{}", src.id.0);
            if audio_dir.join(format!("{stem}.wav")).exists() {
                src.path = format!("Audio Files/{stem}.wav");
                src.unsaved = false;
                files.insert(Arc::as_ptr(audio), src.path.clone());
                continue;
            }
        }
        let opts = EncodeOptions { format: FileFormat::Wav, bit_depth: openpt_audio_io::BitDepth::Float32, dither: false, bwf: None };
        let bytes = openpt_audio_io::encode(&audio.to_buffer(), &opts).map_err(|err| EngineError::Io(err.to_string()))?;
        let (name, new) = store_wav(&audio_dir, &stem, &bytes)?;
        src.path = format!("Audio Files/{name}");
        src.unsaved = false;
        src.format = FileFormat::Wav;
        files.insert(Arc::as_ptr(audio), src.path.clone());
        written += usize::from(new);
    }
    if written > 0 {
        sync_dir(&audio_dir);
    }
    s.folder = Some(dir.clone());
    if !overwrite && let Some(stem) = p.file_stem().and_then(|x| x.to_str()) {
        s.name = stem.to_string();
    }
    let text = s.to_json().map_err(|err| EngineError::Io(err.to_string()))?;
    make_dir(&dir)?;
    let tmp = p.with_extension("openpt.tmp");
    if !overwrite && read_file(&p).is_ok_and(|old| old != text.as_bytes()) {
        back_up(&p);
    }
    replace_file(&tmp, &p, text.as_bytes())?;
    Ok((s, written, p))
}

pub fn replace_file(tmp: &Path, file: &Path, bytes: &[u8]) -> Result<()> {
    crate::file_access::check_write(file).map_err(EngineError::Io)?;
    crate::file_access::check_write(tmp).map_err(EngineError::Io)?;
    replace_with(tmp, file, write_synced(tmp, bytes))
}

fn replace_with(tmp: &Path, file: &Path, written: std::io::Result<()>) -> Result<()> {
    if let Err(err) = written.and_then(|()| std::fs::rename(tmp, file)) {
        let _ = std::fs::remove_file(tmp);
        return Err(EngineError::Io(format!("{}: {err}", file.display())));
    }
    sync_dir(file.parent().unwrap_or(Path::new("")));
    Ok(())
}

fn sync_dir(dir: &Path) {
    let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
    let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
}

fn write_synced(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

fn back_up(file: &Path) {
    let (Some(dir), Some(stem), Some(ext)) = (file.parent(), file.file_stem().and_then(|x| x.to_str()), file.extension().and_then(|x| x.to_str()))
    else {
        return;
    };
    let backups = dir.join("Backups");
    if let Err(err) = crate::file_access::check_write(&backups) {
        log::warn!("no backup of {}: {err}", file.display());
        return;
    }
    let prefix = format!("{stem} backup ");
    let suffix = format!(".{ext}");
    let numbers: Vec<u32> = std::fs::read_dir(&backups)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| f.file_name().to_str()?.strip_prefix(&prefix)?.strip_suffix(&suffix)?.parse().ok())
        .collect();
    let next = numbers.iter().max().map_or(1, |n| n.saturating_add(1));
    let copied = std::fs::create_dir_all(&backups).and_then(|()| std::fs::copy(file, backups.join(format!("{prefix}{next}{suffix}"))));
    if let Err(err) = copied {
        log::warn!("no backup of {}: {err}", file.display());
        return;
    }
    for n in numbers.into_iter().filter(|n| n.saturating_add(10) <= next) {
        let _ = std::fs::remove_file(backups.join(format!("{prefix}{n}{suffix}")));
    }
}

pub fn session_file(path: &str) -> PathBuf {
    let p = PathBuf::from(path);
    let is_file = crate::file_access::check_write(&p).is_ok() && p.is_file();
    if p.extension().is_none() && !is_file { p.with_extension(openpt_model::SESSION_EXTENSION) } else { p }
}

pub fn replaces(e: &Engine, command: &str, file: &Path) -> bool {
    match command {
        "session.save" | "session.save_as" | "session.save_copy" => {
            file.exists() && !e.path.as_deref().is_some_and(|own| same_path(Path::new(own), file))
        }
        "session.new" | "session.save_template" | "file.export_selected_tracks_as_session" => file.exists(),
        _ => false,
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let full = |p: &Path| if p.as_os_str().is_empty() { Path::new(".").canonicalize() } else { p.canonicalize() };
    a == b || matches!((full(a), full(b)), (Ok(x), Ok(y)) if x == y)
}

fn store_wav(dir: &Path, stem: &str, bytes: &[u8]) -> Result<(String, bool)> {
    use std::io::Write;
    for k in 0..10_000u32 {
        let name = if k == 0 { format!("{stem}.wav") } else { format!("{stem}_{k:02}.wav") };
        let path = dir.join(&name);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                if let Err(err) = f.write_all(bytes).and_then(|()| f.sync_all()) {
                    let _ = std::fs::remove_file(&path);
                    return Err(EngineError::Io(format!("{}: {err}", path.display())));
                }
                return Ok((name, true));
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                if std::fs::metadata(&path).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(&path).is_ok_and(|b| b == bytes) {
                    return Ok((name, false));
                }
            }
            Err(err) => return Err(EngineError::Io(format!("{}: {err}", path.display()))),
        }
    }
    Err(EngineError::Io(format!("{}: no free file name for {stem}", dir.display())))
}

fn audio_near(path: &Path, dir: &Path) -> Option<PathBuf> {
    let name = path.file_name()?;
    let root = path.ancestors().nth(3)?.file_name()?;
    if root != "Autosave" && root != "Autosave History" {
        return None;
    }
    Some(dir.join("Audio Files").join(name)).filter(|p| file_found(p))
}

pub fn open_session(e: &mut Engine, path: &str) -> Result<Vec<String>> {
    open_session_from(e, path, None)
}

pub(crate) fn open_session_from(e: &mut Engine, path: &str, home: Option<&Path>) -> Result<Vec<String>> {
    if is_ptx_path(path) {
        let (s, media) = ptx_session_media(path)?;
        let n = s.tracks.len();
        let clips: usize = s.tracks.iter().map(|t| t.clips().len()).sum();
        e.replace_session(s);
        e.path = None;
        e.message(format!("Opened from Pro Tools: {n} tracks, {clips} clips. Save to keep it as an OpenPT session."));
        for m in &media {
            e.message(format!("missing media: {m}"));
        }
        return Ok(media);
    }
    let text = read_text(path)?;
    let mut s = Session::from_json(&text).map_err(|err| EngineError::Io(err.to_string()))?;
    let dir = Path::new(path).parent().map(Path::to_path_buf).unwrap_or_default();
    let mut missing = Vec::new();
    let mut files = DecodedFiles::new();
    for src in &mut s.sources {
        let mut p = if Path::new(&src.path).is_absolute() { PathBuf::from(&src.path) } else { dir.join(&src.path) };
        if !file_found(&p)
            && let Some(near) = [Some(dir.as_path()), home].into_iter().flatten().find_map(|d| audio_near(&p, d))
        {
            log::info!("{} was moved: using {}", p.display(), near.display());
            src.path = near.to_string_lossy().into_owned();
            p = near;
        }
        match decode_file(&mut files, &p, s.sample_rate.hz()) {
            Ok(audio) => s.pool.insert(src.id, audio),
            Err(err) => missing.push(err),
        }
    }
    missing.extend(relink_videos(&mut s, &dir));
    s.folder = Some(dir);
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    openpt_vst3_host::ara_set_pending_archives(s.ara_archives.iter().filter_map(|(k, t)| Some((k.clone(), openpt_model::b64::decode(t)?))).collect());
    e.replace_session(s);
    e.path = Some(path.to_string());
    for m in &missing {
        e.message(format!("missing media: {m}"));
    }
    Ok(missing)
}

fn decode_source(bytes: &[u8], ext: Option<&str>, rate: u32) -> std::result::Result<Arc<SourceAudio>, String> {
    let (_, buf) = openpt_audio_io::decode(bytes, ext).map_err(|err| err.to_string())?;
    let buf = at_rate(buf, rate, MAX_IMPORT_SAMPLES).ok_or("too large to load")?;
    Ok(Arc::new(SourceAudio::new(buf)))
}

pub(crate) fn file_key(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

pub(crate) type DecodedFiles = std::collections::HashMap<PathBuf, std::result::Result<Arc<SourceAudio>, String>>;

pub(crate) fn decode_file(files: &mut DecodedFiles, p: &Path, rate: u32) -> std::result::Result<Arc<SourceAudio>, String> {
    crate::file_access::check_read(p)?;
    files
        .entry(file_key(p))
        .or_insert_with(|| {
            if let Some(a) = crate::audio_cache::cached(p, rate) {
                return Ok(a);
            }
            let bytes = read_file(p).map_err(|_| p.display().to_string())?;
            let a = decode_source(&bytes, p.extension().and_then(|x| x.to_str()), rate).map_err(|err| format!("{}: {err}", p.display()))?;
            Ok(crate::audio_cache::store(p, rate, a))
        })
        .clone()
}

pub const BUNDLE_EXTENSION: &str = "openptz";

const MAX_BUNDLE_ENTRIES: usize = 10_000;
const MAX_BUNDLE_BYTES: u64 = 1 << 30;

pub type DeliverHook = fn(&str, &[u8]) -> std::result::Result<(), String>;

static DELIVER: std::sync::OnceLock<DeliverHook> = std::sync::OnceLock::new();

pub fn set_deliver(h: DeliverHook) {
    let _ = DELIVER.set(h);
}

pub fn write_file(path: &str, bytes: &[u8]) -> Result<()> {
    if cfg!(target_arch = "wasm32") {
        let deliver = DELIVER.get().ok_or_else(|| EngineError::Io("saving files is not available in this build".into()))?;
        let name = Path::new(path).file_name().and_then(|n| n.to_str()).filter(|n| !n.is_empty()).unwrap_or("Untitled");
        return deliver(name, bytes).map_err(EngineError::Io);
    }
    crate::file_access::check_write(path).map_err(EngineError::Io)?;
    std::fs::write(path, bytes).map_err(|err| EngineError::Io(format!("{path}: {err}")))
}

pub fn session_bundle(session: &Session) -> Result<(Vec<u8>, Session)> {
    use std::io::Write as _;
    let zerr = |err: zip::result::ZipError| EngineError::Io(format!("bundle: {err}"));
    let ioerr = |err: std::io::Error| EngineError::Io(format!("bundle: {err}"));
    let mut s = session.clone();
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored).large_file(true);
    let mut taken = std::collections::HashSet::new();
    for src in &mut s.sources {
        let Some(audio) = s.pool.get(src.id) else { continue };
        let base = sanitize_name(&src.name);
        let mut target = format!("Audio Files/{base}.wav");
        let mut k = 1;
        while taken.contains(&target) && k <= 9_999 {
            target = format!("Audio Files/{base}_{k:02}.wav");
            k += 1;
        }
        let opts_wav = EncodeOptions { format: FileFormat::Wav, bit_depth: openpt_audio_io::BitDepth::Float32, dither: false, bwf: None };
        let bytes = openpt_audio_io::encode(&audio.to_buffer(), &opts_wav).map_err(|err| EngineError::Io(err.to_string()))?;
        w.start_file(target.as_str(), opts).map_err(zerr)?;
        w.write_all(&bytes).map_err(ioerr)?;
        taken.insert(target.clone());
        src.path = target;
        src.unsaved = false;
        src.format = FileFormat::Wav;
    }
    let text = s.to_json().map_err(|err| EngineError::Io(err.to_string()))?;
    w.start_file(format!("{}.{}", sanitize_name(&s.name), openpt_model::SESSION_EXTENSION), opts).map_err(zerr)?;
    w.write_all(text.as_bytes()).map_err(ioerr)?;
    let bytes = w.finish().map_err(zerr)?.into_inner();
    Ok((bytes, s))
}

fn save_session_bundle(e: &mut Engine, path: &str) -> Result<usize> {
    let stem = Path::new(path).file_stem().and_then(|x| x.to_str()).filter(|x| !x.is_empty()).map(str::to_string);
    let mut s = e.session().clone();
    if let Some(stem) = stem {
        s.name = stem;
    }
    let (bytes, fresh) = session_bundle(&s)?;
    let file = format!("{}.{BUNDLE_EXTENSION}", sanitize_name(&fresh.name));
    write_file(&file, &bytes)?;
    let written = fresh.sources.iter().filter(|x| fresh.pool.get(x.id).is_some()).count();
    *e.session_mut() = fresh;
    e.path = Some(file);
    e.mark_clean();
    Ok(written)
}

pub fn open_session_bytes(e: &mut Engine, name: &str, bytes: &[u8]) -> Result<Vec<String>> {
    let (text, mut files) = if bytes.starts_with(b"PK\x03\x04") {
        read_bundle(bytes)?
    } else {
        (String::from_utf8(bytes.to_vec()).map_err(|_| EngineError::Io(format!("{name}: not a OpenPT session")))?, std::collections::HashMap::new())
    };
    let mut s = Session::from_json(&text).map_err(|err| EngineError::Io(format!("{name}: {err}")))?;
    let mut missing = Vec::new();
    for src in &s.sources {
        match files.remove(&src.path) {
            Some(audio) => match decode_source(&audio, Path::new(&src.path).extension().and_then(|x| x.to_str()), s.sample_rate.hz()) {
                Ok(audio) => s.pool.insert(src.id, audio),
                Err(err) => missing.push(format!("{}: {err}", src.path)),
            },
            None => missing.push(src.path.clone()),
        }
    }
    missing.extend(s.videos.iter().map(|v| v.path.clone()));
    let stem = Path::new(name).file_stem().and_then(|x| x.to_str()).filter(|x| !x.is_empty()).unwrap_or("Untitled").to_string();
    e.replace_session(s);
    e.path = Some(format!("{}.{BUNDLE_EXTENSION}", sanitize_name(&stem)));
    for m in &missing {
        e.message(format!("missing media: {m}"));
    }
    Ok(missing)
}

fn read_bundle(bytes: &[u8]) -> Result<(String, std::collections::HashMap<String, Vec<u8>>)> {
    use std::io::Read as _;
    let zerr = |err: zip::result::ZipError| EngineError::Io(format!("bundle: {err}"));
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(zerr)?;
    if z.len() > MAX_BUNDLE_ENTRIES {
        return Err(EngineError::Io("bundle: too many files".into()));
    }
    let (mut text, mut files, mut total) = (None, std::collections::HashMap::new(), 0u64);
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(zerr)?;
        if f.is_dir() {
            continue;
        }
        let rel = f.name().map_err(zerr)?.to_string();
        let size = f.size();
        total = total.saturating_add(size);
        if total > MAX_BUNDLE_BYTES {
            return Err(EngineError::Io("bundle: too large".into()));
        }
        let mut data = Vec::new();
        f.by_ref().take(size).read_to_end(&mut data).map_err(|err| EngineError::Io(format!("bundle: {rel}: {err}")))?;
        let is_session = !rel.contains('/') && Path::new(&rel).extension().and_then(|x| x.to_str()) == Some(openpt_model::SESSION_EXTENSION);
        if is_session && text.is_none() {
            text = Some(String::from_utf8(data).map_err(|_| EngineError::Io(format!("bundle: {rel} is not text")))?);
        } else {
            files.insert(rel, data);
        }
    }
    let text = text.ok_or_else(|| EngineError::Io("bundle: no .openpt session inside".into()))?;
    Ok((text, files))
}

fn take_path(e: &Engine, unsaved_dir: &Path, track: &str) -> PathBuf {
    let dir = e.path.as_deref().and_then(|p| Path::new(p).parent()).unwrap_or(unsaved_dir);
    let take_no = e.session().sources.len() + 1;
    let file = |n: usize| dir.join("Audio Files").join(format!("{}_{n:02}.wav", sanitize_name(track)));
    (take_no..take_no + 1_000).map(file).find(|p| !p.exists()).unwrap_or_else(|| file(take_no))
}

pub fn plan_prints(e: &Engine, unsaved_dir: &Path) -> Vec<(TrackId, usize, PathBuf)> {
    let armed = e.session().tracks.iter().filter(|t| t.mixer.record_arm && openpt_mix::prints_bus(t));
    armed.map(|t| (t.id, t.channels(), take_path(e, unsaved_dir, &t.name))).collect()
}

pub fn plan_takes(e: &Engine, unsaved_dir: &Path, input_channels: usize) -> Vec<(TrackId, Vec<usize>, PathBuf)> {
    let s = e.session();
    s.tracks
        .iter()
        .filter(|t| t.mixer.record_arm && t.kind == TrackKind::Audio && !t.inactive && !openpt_mix::prints_bus(t))
        .map(|t| {
            let first = match &t.mixer.input {
                openpt_model::Route::Hardware(h) => s.input_first_channel(h),
                _ => 0,
            };
            let inputs = (0..t.channels()).map(|k| first.saturating_add(k) % input_channels.max(1)).collect();
            (t.id, inputs, take_path(e, unsaved_dir, &t.name))
        })
        .collect()
}

pub fn plan_midi_takes(e: &Engine) -> Vec<TrackId> {
    e.session().tracks.iter().filter(|t| t.mixer.record_arm && t.kind.is_midi() && !t.inactive).map(|t| t.id).collect()
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Recording {
    pub start: Samples,
    pub pass: Option<Samples>,
    pub punch: Option<Range>,
    pub rate: u32,
    pub takes: Vec<Take>,
    #[serde(default)]
    pub skip: Samples,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Take {
    pub track: TrackId,
    pub path: PathBuf,
    pub channels: usize,
}

pub fn halve_take(path: &Path) -> std::result::Result<(), String> {
    const TAPS: usize = 63;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (info, buf) = openpt_audio_io::decode(&bytes, Some("wav")).map_err(|e| e.to_string())?;
    let mid = (TAPS / 2) as f64;
    let h: Vec<f32> = (0..TAPS)
        .map(|i| {
            let x = i as f64 - mid;
            let sinc = if x == 0.0 { 0.5 } else { (std::f64::consts::PI * x / 2.0).sin() / (std::f64::consts::PI * x) };
            let w = 0.42 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (TAPS - 1) as f64).cos()
                + 0.08 * (4.0 * std::f64::consts::PI * i as f64 / (TAPS - 1) as f64).cos();
            (sinc * w) as f32
        })
        .collect();
    let channels = buf
        .channels
        .iter()
        .map(|x| {
            (0..x.len().div_ceil(2))
                .map(|o| {
                    let c = 2 * o;
                    h.iter().enumerate().map(|(k, hk)| hk * x.get((c + k).wrapping_sub(TAPS / 2)).copied().unwrap_or(0.0)).sum()
                })
                .collect()
        })
        .collect();
    let bit_depth = match info.sample_format {
        openpt_audio_io::SampleFormat::Int16 => openpt_audio_io::BitDepth::Int16,
        openpt_audio_io::SampleFormat::Float32 | openpt_audio_io::SampleFormat::Float64 => openpt_audio_io::BitDepth::Float32,
        _ => openpt_audio_io::BitDepth::Int24,
    };
    let out = AudioBuffer { sample_rate: buf.sample_rate, channels };
    let opts = EncodeOptions { format: FileFormat::Wav, bit_depth, dither: false, bwf: info.bwf };
    let bytes = openpt_audio_io::encode(&out, &opts).map_err(|e| e.to_string())?;
    std::fs::write(path, bytes).map_err(|e| e.to_string())
}

pub fn place_recording(e: &mut Engine, plan: &Recording, takes: Vec<(TrackId, PathBuf)>) -> Vec<openpt_model::ClipId> {
    let ids = add_recording_skipping(e, plan.start, takes, plan.pass, plan.skip);
    if let Some(p) = plan.punch {
        let clips: Vec<u64> = ids.iter().map(|c| c.0).collect();
        let _ = e.execute_merged("edit.trim_to_fill_selection", &json!({"clips": clips, "start": p.start, "end": p.end}), "record");
    }
    ids
}

pub fn place_midi_takes(e: &mut Engine, takes: Vec<MidiTake>, punch: Option<Range>, merge: bool, pass: Option<Samples>) -> Vec<openpt_model::ClipId> {
    let before = e.session_arc();
    let mut out = Vec::new();
    let s = e.session_mut();
    let sr = s.sample_rate;
    let tempo = s.tempo.clone();

    for take in takes {
        let tid = TrackId(take.track_id);
        let Some(track) = s.track(tid) else {
            continue;
        };
        let track_name = track.name.clone();

        let mut merged = false;
        if merge
            && let Some(t) = s.track_mut(tid)
            && let Some(pl) = t.playlist_mut()
        {
            for clip in &mut pl.clips {
                let c_end = clip.start.saturating_add(clip.length);
                let overlaps = clip.start < take.start.saturating_add(take.length) && c_end > take.start;
                if overlaps && let ClipContent::Midi { sequence } = &mut clip.content {
                    let new_start = clip.start.min(take.start);
                    let new_end = (take.start.saturating_add(take.length)).max(c_end);
                    let new_base_ticks = tempo.samples_to_ticks(new_start, sr);

                    let clip_base_ticks = tempo.samples_to_ticks(clip.start, sr);
                    let clip_shift_ticks = clip_base_ticks.saturating_sub(new_base_ticks);

                    let take_base_ticks = tempo.samples_to_ticks(take.start, sr);
                    let take_shift_ticks = take_base_ticks.saturating_sub(new_base_ticks);

                    if clip_shift_ticks > 0 {
                        for note in &mut sequence.notes {
                            note.start = note.start.saturating_add(clip_shift_ticks);
                        }
                        for ctrl in &mut sequence.ctrls {
                            ctrl.tick = ctrl.tick.saturating_add(clip_shift_ticks);
                        }
                    }

                    for note in &take.sequence.notes {
                        let mut n = *note;
                        n.start = n.start.saturating_add(take_shift_ticks);
                        sequence.notes.push(n);
                    }
                    for ctrl in &take.sequence.ctrls {
                        let mut c = *ctrl;
                        c.tick = c.tick.saturating_add(take_shift_ticks);
                        sequence.ctrls.push(c);
                    }
                    sequence.sort();
                    clip.start = new_start;
                    clip.length = new_end.saturating_sub(new_start).max(1);
                    out.push(clip.id);
                    merged = true;
                    break;
                }
            }
        }

        if !merged {
            let pass_len = pass.unwrap_or(take.length).max(1);
            let take_len = take.length;
            let take_base_ticks = tempo.samples_to_ticks(take.start, sr);
            for offset in (0..take_len).step_by(usize::try_from(pass_len).unwrap_or(usize::MAX)).take(1_000) {
                let n = pass_len.min(take_len - offset);
                if offset > 0 && n < pass_len / 8 {
                    break;
                }
                if offset > 0
                    && let Some(t) = s.track_mut(tid)
                {
                    t.playlists.push(openpt_model::Playlist::new(format!("{}.{:02}", t.name, t.playlists.len() + 1)));
                    t.active_playlist = t.playlists.len().saturating_sub(1);
                }
                let pass_start = take.start + offset;
                let pass_end = pass_start + n;
                let target_base_ticks = tempo.samples_to_ticks(take.start, sr);

                let mut pass_notes = Vec::new();
                for note in &take.sequence.notes {
                    let note_sample = tempo.tick_to_samples(take_base_ticks.saturating_add(note.start), sr);
                    if note_sample >= pass_start && note_sample < pass_end {
                        let mut n = *note;
                        let sample_in_pass = note_sample - offset;
                        let tick_in_pass = tempo.samples_to_ticks(sample_in_pass, sr).saturating_sub(target_base_ticks);
                        n.start = tick_in_pass;
                        pass_notes.push(n);
                    }
                }

                let mut pass_ctrls = Vec::new();
                for ctrl in &take.sequence.ctrls {
                    let ctrl_sample = tempo.tick_to_samples(take_base_ticks.saturating_add(ctrl.tick), sr);
                    if ctrl_sample >= pass_start && ctrl_sample < pass_end {
                        let mut c = *ctrl;
                        let sample_in_pass = ctrl_sample - offset;
                        let tick_in_pass = tempo.samples_to_ticks(sample_in_pass, sr).saturating_sub(target_base_ticks);
                        c.tick = tick_in_pass;
                        pass_ctrls.push(c);
                    }
                }

                let mut pass_seq = openpt_midi::Sequence { notes: pass_notes, ctrls: pass_ctrls };
                pass_seq.sort();

                let cid = s.new_clip_id();
                let name = format!("{}_Take", track_name);
                let clip = Clip::midi(cid, name, take.start, n, pass_seq);
                crate::edit::place_clip(s, tid, clip);
                out.push(cid);
            }
        }
    }

    if let Some(p) = punch {
        let clips: Vec<u64> = out.iter().map(|c| c.0).collect();
        let _ = e.execute_merged("edit.trim_to_fill_selection", &json!({"clips": clips, "start": p.start, "end": p.end}), "record");
    }

    if !out.is_empty() {
        e.push_undo("Record", before);
    }
    out
}

pub fn add_recording(e: &mut Engine, start: Samples, takes: Vec<(TrackId, PathBuf)>, pass: Option<Samples>) -> Vec<openpt_model::ClipId> {
    add_recording_skipping(e, start, takes, pass, 0)
}

pub fn add_recording_skipping(
    e: &mut Engine,
    start: Samples,
    takes: Vec<(TrackId, PathBuf)>,
    pass: Option<Samples>,
    skip: Samples,
) -> Vec<openpt_model::ClipId> {
    let before = e.session_arc();
    let mut out = Vec::new();
    for (tid, path) in takes {
        let read =
            read_file(&path).and_then(|b| openpt_audio_io::decode(&b, None).map_err(|err| EngineError::Io(format!("{}: {err}", path.display()))));
        let Ok((_, buf)) = read.inspect_err(|err| e.message(err.to_string())) else { continue };
        let s = e.session_mut();
        if s.track(tid).is_none() {
            continue;
        }
        let resampled = buf.sample_rate != s.sample_rate.hz();
        let name = path.file_stem().and_then(|x| x.to_str()).unwrap_or("Take");
        let src = add_source(s, name, buf, Some(&path.to_string_lossy()), FileFormat::Wav);
        let Some(x) = s.sources.last_mut() else { continue };
        x.unsaved = resampled;
        let len = i64::try_from(x.frames).unwrap_or(0);
        let skip = skip.clamp(0, len.saturating_sub(1).max(0));
        let pass = pass.unwrap_or(len - skip).max(1);
        for offset in (skip..len).step_by(usize::try_from(pass).unwrap_or(usize::MAX)).take(1_000) {
            let n = pass.min(len - offset);
            if offset > skip && n < pass / 8 {
                break;
            }
            if offset > skip
                && let Some(t) = s.track_mut(tid)
            {
                t.playlists.push(openpt_model::Playlist::new(format!("{}.{:02}", t.name, t.playlists.len() + 1)));
                t.active_playlist = t.playlists.len() - 1;
            }
            let cid = s.new_clip_id();
            crate::edit::place_clip(s, tid, Clip::audio(cid, name, src, offset, start, n));
            out.push(cid);
        }
    }
    if !out.is_empty() {
        e.push_undo("Record", before);
    }
    out
}

pub fn align_take(start: Samples, anchor: Option<(Samples, u64)>, first_us: Option<u64>, rate: u32, offset: i32) -> (Samples, Samples) {
    let late = match (anchor, first_us) {
        (Some((pos, heard_us)), Some(first)) => {
            let dt = (first as f64 - heard_us as f64) / 1_000_000.0;
            (start - pos) as f64 - dt * f64::from(rate)
        }
        _ => 0.0,
    };
    let skip = late.round() as Samples + Samples::from(offset);
    if skip >= 0 { (start, skip) } else { (start - skip, 0) }
}

pub fn live_span(start: Samples, pass: Option<Samples>, punch: Option<Range>, len: Samples) -> Option<(Samples, Range)> {
    let origin = start.saturating_sub(pass.filter(|p| *p > 0).map_or(0, |p| len / p * p));
    let span = Range::new(start, origin.saturating_add(len));
    Some((origin, span.intersect(&punch.unwrap_or(span))?))
}

#[cfg(test)]
mod record_tests {
    use super::*;
    use serde_json::json;

    fn armed(e: &mut Engine, name: &str, format: &str, input: &str) -> TrackId {
        let id = e.execute("track.new", &json!({"name": name, "format": format})).unwrap()["tracks"][0].as_u64().unwrap();
        e.execute("track.input", &json!({"tracks": [id], "input": input})).unwrap();
        e.execute("mix.record_arm", &json!({"tracks": [id], "value": true})).unwrap();
        TrackId(id)
    }

    fn write_take(path: &Path, frames: usize) {
        let mut bytes = openpt_audio_io::wav_float_header(1, 48_000, frames as u64).unwrap();
        bytes.extend((0..frames).flat_map(|i| (i as f32 / frames as f32 - 0.5).to_le_bytes()));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn takes_line_up_with_what_was_heard() {
        let anchor = Some((48_000, 1_000_000));
        assert_eq!(align_take(48_000, anchor, Some(900_000), 48_000, 0), (48_000, 4_800), "captured before playback was heard");
        assert_eq!(align_take(48_000, anchor, Some(1_050_000), 48_000, 0), (50_400, 0), "captured after it");
        assert_eq!(align_take(48_000, anchor, Some(1_000_000), 48_000, 32), (48_000, 32), "the manual offset adds");
        assert_eq!(align_take(96_000, anchor, Some(2_000_000), 48_000, 0), (96_000, 0), "punched in on the fly");
        assert_eq!(align_take(48_000, None, Some(900_000), 48_000, -5), (48_005, 0));
    }

    #[test]
    fn a_skipped_lead_in_is_left_out_of_the_clip() {
        let dir = std::env::temp_dir().join(format!("openpt-skip-take-{}", std::process::id()));
        let path = dir.join("Audio Files/Vox_01.wav");
        write_take(&path, 10_000);
        let mut e = Engine::default();
        let vox = armed(&mut e, "Vox", "mono", "In 1");
        let clips = add_recording_skipping(&mut e, 48_000, vec![(vox, path)], None, 1_000);
        let clip = e.session().find_clip(clips[0]).unwrap().1.clone();
        assert_eq!((clip.start, clip.length), (48_000, 9_000));
        assert!(matches!(clip.content, openpt_model::ClipContent::Audio { offset: 1_000, .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn armed_tracks_get_new_take_files_used_in_place() {
        let dir = std::env::temp_dir().join(format!("openpt-takes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut e = Engine::default();
        let vox = armed(&mut e, "Vox", "mono", "In 2");
        let gtr = armed(&mut e, "Gtr", "stereo", "In 3-4");
        write_take(&dir.join("Audio Files/Vox_01.wav"), 10);
        let plan = plan_takes(&e, &dir, 4);
        assert_eq!(plan, vec![(vox, vec![1], dir.join("Audio Files/Vox_02.wav")), (gtr, vec![2, 3], dir.join("Audio Files/Gtr_01.wav"))]);
        assert_eq!(plan_takes(&e, &dir, 2)[1].1, vec![0, 1]);

        let session = dir.join("Song.openpt").to_string_lossy().into_owned();
        e.execute("session.save_as", &json!({"path": session})).unwrap();
        write_take(&plan[0].2, 4_800);
        let clips = add_recording(&mut e, 96_000, vec![(vox, plan[0].2.clone())], None);
        let clip = e.session().find_clip(clips[0]).unwrap().1.clone();
        assert_eq!((clip.start, clip.length), (96_000, 4_800));
        assert_eq!(save_session(&mut e, &session).unwrap(), 0);
        let src = e.session().sources.last().unwrap().clone();
        assert_eq!((src.name.as_str(), src.path.as_str(), src.unsaved, src.frames), ("Vox_02", "Audio Files/Vox_02.wav", false, 4_800));
        e.execute("edit.undo", &json!({})).unwrap();
        assert!(e.session().find_clip(clips[0]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_loop_take_becomes_one_clip_per_pass_and_autosaves_in_place() {
        let dir = std::env::temp_dir().join(format!("openpt-loop-take-{}", std::process::id()));
        let path = dir.join("Audio Files/Vox_01.wav");
        write_take(&path, 1_050);
        let mut e = Engine::default();
        let vox = armed(&mut e, "Vox", "mono", "In 1");
        assert_eq!(add_recording(&mut e, 1_000, vec![(vox, path.clone())], Some(400)).len(), 3);
        assert_eq!(save_copy(&e, &dir.join("Untitled.openpt").to_string_lossy()).unwrap(), 0);
        let t = e.session().track(vox).unwrap();
        let passes: Vec<_> = t.playlists.iter().flat_map(|p| p.clips.iter().map(|c| (c.source_offset(), c.start, c.length))).collect();
        assert_eq!(passes, vec![(0, 1_000, 400), (400, 1_000, 400), (800, 1_000, 250)]);
        assert_eq!((t.active_playlist, t.playlists[2].name.as_str()), (2, "Vox.03"));
        e.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(e.session().track(vox).unwrap().playlists.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_take_shows_the_pass_under_way_within_the_punch_while_it_records() {
        assert_eq!(live_span(1_000, None, None, 0), None);
        assert_eq!(live_span(1_000, None, None, 500), Some((1_000, Range::new(1_000, 1_500))));
        assert_eq!(live_span(1_000, Some(400), None, 900), Some((200, Range::new(1_000, 1_100))));
        assert_eq!(live_span(1_000, Some(400), None, 800), None);
        let punch = Some(Range::new(1_200, 1_400));
        assert_eq!(live_span(1_000, None, punch, 150), None);
        assert_eq!(live_span(1_000, None, punch, 500), Some((1_000, Range::new(1_200, 1_400))));
    }

    #[test]
    fn plan_and_place_midi_takes() {
        let mut e = Engine::default();
        let s = e.session_mut();
        let inst = s.add_track(TrackKind::Instrument, ChannelFormat::Stereo, Some("Synth"));
        let audio = s.add_track(TrackKind::Audio, ChannelFormat::Mono, Some("AudioTrack"));
        s.track_mut(inst).unwrap().mixer.record_arm = true;
        s.track_mut(audio).unwrap().mixer.record_arm = true;

        let midi_plan = plan_midi_takes(&e);
        assert_eq!(midi_plan, vec![inst]);

        let mut seq = openpt_midi::Sequence::default();
        seq.notes.push(openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 960 });

        let take = openpt_midi::MidiTake { track_id: inst.0, start: 48_000, length: 48_000, sequence: seq };

        let clips = place_midi_takes(&mut e, vec![take], None, false, None);
        assert_eq!(clips.len(), 1);
        let clip = e.session().find_clip(clips[0]).unwrap().1;
        assert_eq!(clip.start, 48_000);
        assert_eq!(clip.length, 48_000);
        assert_eq!(clip.name, "Synth_Take");

        e.execute("edit.undo", &json!({})).unwrap();
        assert!(e.session().find_clip(clips[0]).is_none());
    }

    #[test]
    fn place_midi_takes_merge_mode() {
        let mut e = Engine::default();
        let s = e.session_mut();
        let inst = s.add_track(TrackKind::Instrument, ChannelFormat::Stereo, Some("Synth"));
        let mut seq1 = openpt_midi::Sequence::default();
        seq1.notes.push(openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 960 });
        let cid = s.new_clip_id();
        crate::edit::place_clip(s, inst, Clip::midi(cid, "Existing", 0, 48_000, seq1));

        let mut seq2 = openpt_midi::Sequence::default();
        seq2.notes.push(openpt_midi::Note { pitch: 64, velocity: 90, release_velocity: 64, channel: 0, start: 0, length: 960 });
        let take = openpt_midi::MidiTake { track_id: inst.0, start: 0, length: 48_000, sequence: seq2 };

        let clips = place_midi_takes(&mut e, vec![take], None, true, None);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0], cid);
        let clip = e.session().find_clip(cid).unwrap().1;
        if let ClipContent::Midi { sequence } = &clip.content {
            assert_eq!(sequence.notes.len(), 2);
            assert_eq!(sequence.notes[0].pitch, 60);
            assert_eq!(sequence.notes[1].pitch, 64);
        } else {
            panic!("Expected MIDI clip content");
        }
    }

    #[test]
    fn place_midi_takes_merge_with_take_starting_earlier() {
        let mut e = Engine::default();
        let s = e.session_mut();
        let inst = s.add_track(TrackKind::Instrument, ChannelFormat::Stereo, Some("Synth"));
        let mut seq1 = openpt_midi::Sequence::default();
        seq1.notes.push(openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 960 });
        let cid = s.new_clip_id();
        crate::edit::place_clip(s, inst, Clip::midi(cid, "Existing", 48_000, 48_000, seq1));

        let mut seq2 = openpt_midi::Sequence::default();
        seq2.notes.push(openpt_midi::Note { pitch: 55, velocity: 80, release_velocity: 64, channel: 0, start: 0, length: 480 });
        let take = openpt_midi::MidiTake { track_id: inst.0, start: 24_000, length: 48_000, sequence: seq2 };

        let clips = place_midi_takes(&mut e, vec![take], None, true, None);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0], cid);
        let clip = e.session().find_clip(cid).unwrap().1;
        assert_eq!(clip.start, 24_000, "clip start must expand backwards to take start");
        if let ClipContent::Midi { sequence } = &clip.content {
            assert_eq!(sequence.notes.len(), 2);
            assert_eq!(sequence.notes[0].pitch, 55);
            assert_eq!(sequence.notes[0].start, 0);
            assert_eq!(sequence.notes[1].pitch, 60);
            assert!(sequence.notes[1].start > 0);
        } else {
            panic!("Expected MIDI clip content");
        }
    }

    #[test]
    fn place_midi_takes_loop_record_passes() {
        let mut e = Engine::default();
        let s = e.session_mut();
        let inst = s.add_track(TrackKind::Instrument, ChannelFormat::Stereo, Some("Synth"));
        let mut seq = openpt_midi::Sequence::default();
        seq.notes.push(openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 480 });
        let pass2_tick = s.tempo.samples_to_ticks(48_000, s.sample_rate);
        seq.notes.push(openpt_midi::Note { pitch: 64, velocity: 90, release_velocity: 64, channel: 0, start: pass2_tick, length: 480 });

        let take = openpt_midi::MidiTake { track_id: inst.0, start: 0, length: 96_000, sequence: seq };
        let clips = place_midi_takes(&mut e, vec![take], None, false, Some(48_000));
        assert_eq!(clips.len(), 2);
        let t = e.session().track(inst).unwrap();
        assert_eq!(t.playlists.len(), 2);
        assert_eq!(t.playlists[1].name, "Synth.02");
        assert_eq!(t.active_playlist, 1);
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;

    #[test]
    fn autosave_copy_leaves_document_untouched_and_reuses_audio() {
        let mut e = crate::demo::demo_engine();
        e.execute("mix.volume", &serde_json::json!({"track": "Kick", "db": -7.0})).unwrap();
        let dir = std::env::temp_dir().join(format!("openpt-autosave-{}", std::process::id()));
        let path = dir.join("Midnight Groove.openpt");
        let p = path.to_string_lossy().into_owned();
        let n1 = save_copy(&e, &p).unwrap();
        let n2 = save_copy(&e, &p).unwrap();
        assert!(n1 >= 5);
        assert_eq!(n2, 0, "second autosave must not rewrite audio");
        assert!(e.is_dirty() && e.path.is_none());
        let mut r = Engine::default();
        open_session(&mut r, &p).unwrap();
        assert_eq!(r.session().track_by_name("Kick").unwrap().mixer.volume_db, -7.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn with_take(level: f32) -> Engine {
        let mut e = Engine::default();
        let s = e.session_mut();
        let t = s.add_track(TrackKind::Audio, ChannelFormat::Mono, None);
        let src = add_source(s, "Audio 1_02", AudioBuffer { sample_rate: 48_000, channels: vec![vec![level; 4_800]] }, None, FileFormat::Wav);
        let id = s.new_clip_id();
        crate::edit::place_clip(s, t, Clip::audio(id, "Audio 1_02", src, 0, 0, 4_800));
        e
    }

    fn reopen(path: &str) -> Engine {
        let mut r = Engine::default();
        assert_eq!(open_session(&mut r, path).unwrap(), Vec::<String>::new());
        r
    }

    #[test]
    fn saving_never_replaces_audio_of_another_session() {
        let dir = std::env::temp_dir().join(format!("openpt-no-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = |p: &str| dir.join(p).to_string_lossy().into_owned();
        save_session(&mut with_take(0.5), &path("A/A.openpt")).unwrap();
        save_session(&mut with_take(-0.25), &path("A/A v2.openpt")).unwrap();
        save_session(&mut with_take(0.75), &path("B/B.openpt")).unwrap();
        save_session(&mut reopen(&path("B/B.openpt")), &path("A/B.openpt")).unwrap();
        let levels = ["A/A.openpt", "A/A v2.openpt", "B/B.openpt", "A/B.openpt"].map(|p| {
            let r = reopen(&path(p));
            r.session().pool.get(r.session().sources[0].id).unwrap().sample(0, 0)
        });
        assert_eq!(levels, [0.5, -0.25, 0.75, 0.75]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn consolidating_twice_keeps_both_renders() {
        let dir = std::env::temp_dir().join(format!("openpt-consolidate-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        let mut e = crate::demo::demo_engine();
        let kick = e.session().track_by_name("Kick").unwrap().id;
        let end = e.session().content_end();
        let render = |e: &Engine| openpt_mix::render_clips(e.session(), kick, Range::new(0, end));
        e.execute("edit.consolidate", &json!({"tracks": [kick.0], "start": 500_000, "end": 560_000})).unwrap();
        save_session(&mut e, &path).unwrap();
        e.execute("edit.consolidate", &json!({"tracks": [kick.0], "start": 1_400_000, "end": 1_500_000})).unwrap();
        save_session(&mut e, &path).unwrap();
        assert!(render(&reopen(&path)) == render(&e));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_after_undo_reuses_the_saved_audio() {
        let dir = std::env::temp_dir().join(format!("openpt-undo-resave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        let mut e = with_take(0.5);
        e.execute("track.new", &json!({})).unwrap();
        assert_eq!(save_session(&mut e, &path).unwrap(), 1);
        e.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(save_session(&mut e, &path).unwrap(), 0);
        assert_eq!(std::fs::read_dir(dir.join("Audio Files")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_audio_is_trusted_only_in_the_folder_it_was_saved_in() {
        let dir = std::env::temp_dir().join(format!("openpt-own-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = |p: &str| dir.join(p).to_string_lossy().into_owned();
        let level = |r: &Engine| r.session().pool.get(r.session().sources[0].id).unwrap().sample(0, 0);
        save_session(&mut with_take(-0.25), &path("B/Other.openpt")).unwrap();
        let mut e = with_take(0.5);
        save_session(&mut e, &path("A/A.openpt")).unwrap();
        e.execute("track.new", &json!({})).unwrap();
        save_session(&mut e, &path("B/B.openpt")).unwrap();
        e.execute("edit.undo", &json!({})).unwrap();
        e.execute("session.save", &json!({})).unwrap();
        assert_eq!(level(&reopen(&path("B/B.openpt"))), 0.5);
        e.execute("session.save_copy", &json!({"path": path("A/Copy.openpt")})).unwrap();
        e.execute("session.save", &json!({})).unwrap();
        assert_eq!(level(&reopen(&path("B/B.openpt"))), 0.5);
        std::fs::remove_file(dir.join("A/Audio Files/Audio 1_02.wav")).unwrap();
        let mut missing = Engine::default();
        open_session(&mut missing, &path("A/A.openpt")).unwrap();
        save_session(&mut missing, &path("B/Moved.openpt")).unwrap();
        let mut r = Engine::default();
        assert_eq!(
            open_session(&mut r, &path("B/Moved.openpt")).unwrap(),
            vec![dir.join("A").join("Audio Files/Audio 1_02.wav").display().to_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_over_another_session_needs_replace() {
        let dir = std::env::temp_dir().join(format!("openpt-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        let mut first = with_take(0.5);
        first.execute("session.save_as", &json!({"path": path})).unwrap();
        first.execute("session.save", &json!({})).unwrap();
        first.execute("session.save_as", &json!({"path": dir.join("Song")})).unwrap();
        assert!(first.execute("session.save_template", &json!({"path": path})).is_err());
        let mut second = with_take(-0.25);
        let track = second.session().tracks[0].id.0;
        for id in ["session.save", "session.save_as", "session.save_copy", "session.save_template", "file.export_selected_tracks_as_session"] {
            let err = second.execute(id, &json!({"path": path, "tracks": [track]})).unwrap_err();
            assert!(err.to_string().contains("`replace: true`"), "{id}: {err}");
        }
        assert_eq!(std::fs::read_dir(dir.join("Audio Files")).unwrap().count(), 1);
        Engine::default().execute("session.save_as", &json!({"path": dir.join("New/New.openpt")})).unwrap();
        std::fs::copy(&path, dir.join("Song")).unwrap();
        let mut bare = Engine::default();
        open_session(&mut bare, &dir.join("Song").to_string_lossy()).unwrap();
        bare.execute("session.save", &json!({})).unwrap();
        second.execute("session.save_as", &json!({"path": path, "replace": true})).unwrap();
        let r = reopen(&path);
        assert_eq!(r.session().pool.get(r.session().sources[0].id).unwrap().sample(0, 0), -0.25);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_keeps_the_last_ten_versions_as_backups() {
        let dir = std::env::temp_dir().join(format!("openpt-backups-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Song.openpt");
        let mut e = Engine::default();
        let mut versions = Vec::new();
        for i in 0..12 {
            e.execute("track.new", &json!({"name": format!("T{i}")})).unwrap();
            save_session(&mut e, &path.to_string_lossy()).unwrap();
            save_session(&mut e, &path.to_string_lossy()).unwrap();
            versions.push(std::fs::read(&path).unwrap());
        }
        let backup = |n: usize| std::fs::read(dir.join(format!("Backups/Song backup {n}.openpt"))).ok();
        assert_eq!(std::fs::read_dir(dir.join("Backups")).unwrap().count(), 10);
        assert_eq!((backup(1), backup(2), backup(11)), (None, Some(versions[1].clone()), Some(versions[10].clone())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_gives_sources_that_share_a_path_their_own_files() {
        let mut s = Session::default();
        let loud = AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.5; 64]] };
        let quiet = AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.0; 64]] };
        add_source(&mut s, "tone", loud, Some("Audio Files/tone.wav"), FileFormat::Wav);
        add_source(&mut s, "tone", quiet, Some("Audio Files/tone.wav"), FileFormat::Wav);
        let mut e = Engine::new(s);
        let dir = std::env::temp_dir().join(format!("openpt-shared-path-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Shared.openpt");
        save_session(&mut e, &path.to_string_lossy()).unwrap();
        let paths: Vec<_> = e.session().sources.iter().map(|src| src.path.clone()).collect();
        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0], paths[1], "{paths:?}");
        let a = std::fs::read(dir.join(&paths[0])).unwrap();
        let b = std::fs::read(dir.join(&paths[1])).unwrap();
        assert_ne!(a, b);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod rate_tests {
    use super::*;

    #[test]
    fn a_tiny_sample_rate_is_refused_before_it_is_converted() {
        let buf = |rate| AudioBuffer { sample_rate: rate, channels: vec![vec![0.5; 100]; 2] };
        assert!(at_rate(buf(1), 48_000, 1_000_000).is_none());
        let ok = at_rate(buf(8_000), 48_000, 1_000_000).unwrap();
        assert_eq!((ok.sample_rate, ok.frames()), (48_000, 600));
    }
}

#[cfg(test)]
mod open_tests {
    use super::*;

    #[test]
    fn a_file_named_by_many_sources_is_decoded_once() {
        let dir = std::env::temp_dir().join(format!("openpt-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let audio = AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.25; 480]] };
        std::fs::write(dir.join("k.wav"), openpt_audio_io::encode(&audio, &EncodeOptions::default()).unwrap()).unwrap();
        let mut s = Session::default();
        for _ in 0..3 {
            add_source(&mut s, "k", audio.clone(), Some("k.wav"), FileFormat::Wav);
        }
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        std::fs::write(&path, s.to_json().unwrap()).unwrap();
        let mut e = Engine::default();
        assert!(open_session(&mut e, &path).unwrap().is_empty());
        let (sources, pool) = (&e.session().sources, &e.session().pool);
        let first = pool.get(sources[0].id).unwrap();
        assert!(sources.iter().all(|src| pool.get(src.id).is_some_and(|a| Arc::ptr_eq(a, first))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sources_playing_one_file_share_it_when_saved() {
        let dir = std::env::temp_dir().join(format!("openpt-shared-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Audio Files")).unwrap();
        let audio = AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.25; 480]] };
        std::fs::write(dir.join("Audio Files/k.wav"), openpt_audio_io::encode(&audio, &EncodeOptions::default()).unwrap()).unwrap();
        let mut s = Session::default();
        for _ in 0..3 {
            add_source(&mut s, "k", audio.clone(), Some("Audio Files/k.wav"), FileFormat::Wav);
        }
        s.sources.iter_mut().for_each(|src| src.unsaved = false);
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        std::fs::write(&path, s.to_json().unwrap()).unwrap();
        let mut e = Engine::default();
        open_session(&mut e, &path).unwrap();
        assert_eq!(save_session(&mut e, &path).unwrap(), 0);
        assert!(e.session().sources.iter().all(|src| src.path == "Audio Files/k.wav"));
        assert_eq!(save_copy(&e, &dir.join("copy/Song.openpt").to_string_lossy()).unwrap(), 1);
        assert_eq!(std::fs::read_dir(dir.join("copy/Audio Files")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn a_midi_track_name_is_cut_to_a_length_that_can_be_drawn() {
        let note = openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 960 };
        let sequence = openpt_midi::Sequence { notes: vec![note], ..Default::default() };
        let smf = openpt_midi::Smf { tracks: vec![openpt_midi::SmfTrack { name: "n".repeat(1_000_000), sequence }], ..Default::default() };
        let mut e = Engine::default();
        let ids = import_midi_bytes(&mut e, &openpt_midi::write_smf(&smf).unwrap(), 0, false).unwrap();
        let track = e.session().track(ids[0]).unwrap();
        assert_eq!((track.name.len(), track.clips()[0].name.len()), (openpt_model::MAX_NAME_CHARS, openpt_model::MAX_NAME_CHARS));
    }

    #[test]
    fn midi_longer_than_a_day_is_refused() {
        let held = openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: (1 << 28) - 1 };
        let sequence = openpt_midi::Sequence { notes: vec![held], ..Default::default() };
        let smf = openpt_midi::Smf { tracks: vec![openpt_midi::SmfTrack { name: String::new(), sequence }], ..Default::default() };
        let err = import_midi_bytes(&mut Engine::default(), &openpt_midi::write_smf(&smf).unwrap(), 0, false).unwrap_err();
        assert!(err.to_string().contains("longer than 24 hours"), "{err}");
    }

    #[test]
    fn midi_with_more_meter_changes_than_scores_have_is_refused() {
        let note = openpt_midi::Note { pitch: 60, velocity: 100, release_velocity: 64, channel: 0, start: 0, length: 960 };
        let sequence = openpt_midi::Sequence { notes: vec![note], ..Default::default() };
        let meters = (0..=MAX_MIDI_METERS as i64).map(|bar| (bar * 3840, 4, 4)).collect();
        let smf = openpt_midi::Smf { tracks: vec![openpt_midi::SmfTrack { name: String::new(), sequence }], meters, ..Default::default() };
        let err = import_midi_bytes(&mut Engine::default(), &openpt_midi::write_smf(&smf).unwrap(), 0, true).unwrap_err();
        assert!(err.to_string().contains("meter changes"), "{err}");
    }

    #[test]
    fn new_sources_take_the_first_free_file_name() {
        let mut s = Session::default();
        let buf = || AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.0; 4]] };
        add_source(&mut s, "k", buf(), Some("Audio Files/k-02.wav"), FileFormat::Wav);
        let mut path = || {
            let id = add_source(&mut s, "k", buf(), None, FileFormat::Wav);
            s.source(id).map(|x| x.path.clone()).unwrap_or_default()
        };
        assert_eq!([path(), path(), path()], ["Audio Files/k.wav", "Audio Files/k-2.wav", "Audio Files/k-3.wav"]);
    }
}

#[cfg(all(test, unix))]
mod pipe_tests {
    use super::*;

    #[test]
    fn a_pipe_named_as_media_is_refused_not_waited_on() {
        let dir = std::env::temp_dir().join(format!("openpt-pipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("pipe.wav");
        assert!(std::process::Command::new("mkfifo").arg(&fifo).status().unwrap().success());
        let mut s = Session::default();
        let audio = AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.0; 10]] };
        add_source(&mut s, "pipe", audio, Some(&fifo.to_string_lossy()), FileFormat::Wav);
        let path = dir.join("Song.openpt").to_string_lossy().into_owned();
        std::fs::write(&path, s.to_json().unwrap()).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let pipe = fifo.to_string_lossy().into_owned();
        std::thread::spawn(move || {
            let mut e = Engine::default();
            let imported = e.execute("file.import_audio", &json!({"path": pipe})).is_ok();
            let _ = tx.send((imported, open_session(&mut e, &path).map_err(|err| err.to_string())));
        });
        let (imported, opened) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(!imported);
        assert_eq!(opened.unwrap(), [fifo.display().to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod stem_tests {
    #[test]
    fn stems_one_file_per_track() {
        let mut e = crate::demo::demo_engine();
        let dir = std::env::temp_dir().join(format!("openpt-stems-{}", std::process::id()));
        let r = e
            .execute("file.bounce_stems", &serde_json::json!({"dir": dir.to_string_lossy(), "start": {"seconds": 10.0}, "end": {"seconds": 11.0}}))
            .unwrap();
        let n = r["files"].as_array().map_or(0, Vec::len);
        assert_eq!(n, 7, "{r}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod strip_tests {
    use super::*;

    fn tones(starts: &[Samples], length: Samples) -> (Engine, TrackId) {
        let mut e = Engine::default();
        e.execute("track.new", &json!({"format": "stereo"})).unwrap();
        let t = e.session().tracks[0].id;
        let s = e.session_mut();
        let tone = AudioBuffer { sample_rate: 48_000, channels: vec![vec![0.5; 48_000]; 2] };
        let src = add_source(s, "tone", tone, None, FileFormat::Wav);
        for at in starts {
            let id = s.new_clip_id();
            crate::edit::place_clip(s, t, Clip::audio(id, "tone", src, 0, *at, length));
        }
        (e, t)
    }

    #[test]
    fn clips_past_what_one_render_holds_are_kept() {
        let far = 48_000 * 6000;
        let (mut e, t) = tones(&[0, far], 48_000);
        let r = e.execute("edit.strip_silence", &json!({"track": t.0, "start": 0, "end": far + 96_000})).unwrap();
        assert_eq!(r["clips"], 2);
        assert!(e.session().track(t).unwrap().clips().iter().any(|c| c.start >= far));
    }

    #[test]
    fn more_than_a_day_of_clips_is_refused() {
        let (mut e, t) = tones(&[0], 48_000 * 86_401);
        assert!(e.execute("edit.strip_silence", &json!({"track": t.0, "start": 0, "end": 48_000i64 * 86_402})).is_err());
        assert_eq!(e.session().track(t).unwrap().clips().len(), 1);
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    #[test]
    fn bundle_round_trips_session_and_audio() {
        let mut e = crate::demo::demo_engine();
        e.execute("mix.volume", &serde_json::json!({"track": "Kick", "db": -7.0})).unwrap();
        let (bytes, fresh) = session_bundle(e.session()).unwrap();
        assert!(bytes.starts_with(b"PK\x03\x04"));
        assert!(fresh.sources.iter().all(|s| s.path.starts_with("Audio Files/") && !s.unsaved));
        let mut r = Engine::default();
        let missing = open_session_bytes(&mut r, "Midnight Groove.openptz", &bytes).unwrap();
        assert!(missing.is_empty(), "{missing:?}");
        assert_eq!(r.session().track_by_name("Kick").unwrap().mixer.volume_db, -7.0);
        assert_eq!(r.session().tracks.len(), e.session().tracks.len());
        for src in &e.session().sources {
            let (a, b) = (e.session().pool.get(src.id).unwrap(), r.session().pool.get(src.id).unwrap());
            assert_eq!(a.channels(), b.channels(), "{}: float WAV keeps every sample", src.name);
        }
        assert!(!r.is_dirty());
        assert_eq!(r.path.as_deref(), Some("Midnight Groove.openptz"));
    }

    #[test]
    fn same_named_sources_get_distinct_files() {
        let mut e = crate::demo::demo_engine();
        let name = e.session().sources[0].name.clone();
        let s = e.session_mut();
        let n = s.sources.len();
        s.sources[1].name = name;
        let (bytes, fresh) = session_bundle(e.session()).unwrap();
        let paths: std::collections::HashSet<_> = fresh.sources.iter().map(|s| s.path.clone()).collect();
        assert_eq!(paths.len(), n);
        let mut r = Engine::default();
        assert!(open_session_bytes(&mut r, "x.openptz", &bytes).unwrap().is_empty());
    }

    #[test]
    fn bare_session_opens_with_its_audio_reported_missing() {
        let e = crate::demo::demo_engine();
        let (_, fresh) = session_bundle(e.session()).unwrap();
        let text = fresh.to_json().unwrap();
        let mut r = Engine::default();
        let missing = open_session_bytes(&mut r, "Song.openpt", text.as_bytes()).unwrap();
        assert_eq!(missing.len(), fresh.sources.len());
        assert_eq!(r.session().tracks.len(), fresh.tracks.len());
    }

    #[test]
    fn hostile_bundles_are_errors_not_panics() {
        let mut r = Engine::default();
        for bad in [&b"PK\x03\x04 not really a zip"[..], b"", b"{ not json", b"\xff\xfe\x00"] {
            assert!(open_session_bytes(&mut r, "bad.openptz", bad).is_err());
        }
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        w.start_file("Audio Files/a.wav", zip::write::SimpleFileOptions::default()).unwrap();
        let only_audio = w.finish().unwrap().into_inner();
        assert!(open_session_bytes(&mut r, "a.openptz", &only_audio).is_err());
        assert_eq!(r.session().tracks.len(), 0, "a failed open leaves the document alone");
    }

    #[test]
    fn write_file_writes_to_disk_natively() {
        let p = std::env::temp_dir().join(format!("openpt-write-file-{}.txt", std::process::id()));
        write_file(&p.to_string_lossy(), b"hello").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"hello");
        let _ = std::fs::remove_file(&p);
    }
}

const PTX_MARKER_COLORS: [[u8; 3]; 24] = [
    [40, 50, 255],
    [70, 20, 255],
    [102, 0, 255],
    [147, 2, 222],
    [215, 70, 220],
    [255, 124, 214],
    [251, 53, 142],
    [250, 45, 95],
    [246, 50, 50],
    [250, 95, 35],
    [250, 145, 20],
    [242, 188, 0],
    [224, 224, 0],
    [142, 232, 2],
    [90, 228, 15],
    [40, 222, 40],
    [25, 222, 90],
    [25, 225, 140],
    [35, 228, 190],
    [44, 230, 228],
    [52, 195, 245],
    [63, 154, 255],
    [55, 110, 255],
    [48, 78, 255],
];

pub fn ptx_session(path: &str) -> Result<Session> {
    ptx_session_media(path).map(|x| x.0)
}

pub fn ptx_session_media(path: &str) -> Result<(Session, Vec<String>)> {
    let bytes = std::fs::read(path).map_err(|err| EngineError::Io(format!("{path}: {err}")))?;
    let p = openpt_ptx::read(&bytes).map_err(|err| EngineError::Io(format!("{path}: {err}")))?;
    let name = Path::new(path).file_stem().map_or_else(|| "Pro Tools Session".to_string(), |s| s.to_string_lossy().into_owned());
    let rate = p.sample_rate.and_then(|r| openpt_time::SampleRate::new(r).ok()).unwrap_or(openpt_time::SampleRate::HZ_48000);
    let mut s = Session::new(name, rate);

    #[cfg(not(target_arch = "wasm32"))]
    let vst3 = openpt_vst3_host::cached().unwrap_or_default();
    #[cfg(target_arch = "wasm32")]
    let vst3: Vec<openpt_vst3_host::Vst3Descriptor> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    let mut bus_ids: std::collections::HashMap<&str, openpt_model::BusId> = std::collections::HashMap::new();
    for (name, stereo) in &p.busses {
        let fmt = if *stereo { openpt_model::ChannelFormat::Stereo } else { openpt_model::ChannelFormat::Mono };
        bus_ids.insert(name.as_str(), s.add_bus(name, fmt));
    }
    let route = |name: &Option<String>| -> Option<openpt_model::Route> {
        let n = name.as_deref()?;
        if p.hardware.iter().any(|h| h == n) {
            return Some(openpt_model::Route::Main);
        }
        bus_ids.get(n).map(|b| openpt_model::Route::Bus(*b))
    };
    let mut carried: std::collections::HashMap<String, Vec<&openpt_ptx::Insert>> = std::collections::HashMap::new();
    for t in p.tracks.iter().filter(|t| t.kind == openpt_ptx::TrackKind::Master) {
        let key = match route(&t.output) {
            Some(openpt_model::Route::Bus(_)) => t.output.clone().unwrap_or_default(),
            _ => String::new(),
        };
        carried.entry(key).or_default().extend(t.inserts.iter());
    }
    let add_inserts = |s: &mut Session, id: TrackId, list: &[&openpt_ptx::Insert], stereo: bool, missing: &mut Vec<String>| {
        let mut slot = s.track(id).map_or(0, |t| t.mixer.inserts.iter().take_while(|i| i.is_some()).count());
        for ins in list {
            let found = ptx_plugin(ins, stereo, &vst3);
            if found.is_none() {
                missing.push(ins.name.clone().unwrap_or_else(|| format!("{}{}", ins.manufacturer, ins.product)));
            }
            if let (Some(plugin), Some(tr)) = (found, s.track_mut(id))
                && let Some(cell) = tr.mixer.inserts.get_mut(slot)
            {
                *cell = Some(openpt_model::Insert::new(plugin));
                slot += 1;
            }
        }
    };
    if let Some(list) = carried.get("")
        && let Some(m) = s.tracks.iter().find(|t| t.kind == openpt_model::TrackKind::Master).map(|t| t.id)
    {
        add_inserts(&mut s, m, list, true, &mut missing);
    }
    let mut folder_ids: std::collections::HashMap<&str, TrackId> = std::collections::HashMap::new();
    for t in &p.tracks {
        use openpt_model::TrackKind as K;
        let kind = match t.kind {
            openpt_ptx::TrackKind::Master => continue,
            openpt_ptx::TrackKind::Audio | openpt_ptx::TrackKind::Other(_) => K::Audio,
            openpt_ptx::TrackKind::Midi => K::Midi,
            openpt_ptx::TrackKind::Aux => K::Aux,
            openpt_ptx::TrackKind::Vca => K::Vca,
            openpt_ptx::TrackKind::Folder => K::Folder,
        };
        let format = if t.stereo || kind == K::Folder { openpt_model::ChannelFormat::Stereo } else { openpt_model::ChannelFormat::Mono };
        let id = s.add_track(kind, format, Some(&t.name));
        if kind == K::Folder {
            folder_ids.insert(t.name.as_str(), id);
        }
        if let Some(bus) = t.input.as_ref().filter(|_| kind == K::Aux)
            && let Some(list) = carried.get(bus)
        {
            add_inserts(&mut s, id, list, t.stereo, &mut missing);
        }
        let own: Vec<&openpt_ptx::Insert> = t.inserts.iter().collect();
        add_inserts(&mut s, id, &own, t.stereo, &mut missing);
        let (input, output) = (route(&t.input), route(&t.output));
        if let Some(tr) = s.track_mut(id) {
            tr.mixer.volume_db = t.volume_db;
            if t.pan.len() == tr.mixer.pan.len() {
                tr.mixer.pan.clone_from(&t.pan);
            }
            if matches!(kind, K::Aux | K::Folder)
                && let Some(r) = input
            {
                tr.mixer.input = r;
            }
            tr.folder = t.folder.as_deref().and_then(|f| folder_ids.get(f).copied());
            if let Some(r) = output {
                tr.mixer.output = r;
            }
            for x in &t.sends {
                if let (Some(target), Some(cell)) = (route(&Some(x.target.clone())), tr.mixer.sends.get_mut(x.slot)) {
                    let mut send = openpt_model::SendSlot::new(target);
                    send.level_db = x.level_db;
                    send.pan = if t.stereo { 0.0 } else { x.pan };
                    *cell = Some(send);
                }
            }
        }
    }
    let by_name = |s: &Session, n: &str| s.tracks.iter().find(|t| t.name == n).map(|t| t.id);
    for g in &p.groups {
        let members: Vec<TrackId> = g.members.iter().filter_map(|m| by_name(&s, m)).collect();
        if members.is_empty() {
            continue;
        }
        let vca = g.vca.as_deref().and_then(|v| by_name(&s, v)).filter(|v| s.track(*v).is_some_and(|t| t.kind == openpt_model::TrackKind::Vca));
        let id = openpt_model::GroupId(s.alloc());
        let letter = (b'a'..=b'z').map(char::from).find(|c| !s.groups.iter().any(|x| x.letter == *c)).unwrap_or('z');
        let color = s.next_track_color();
        s.groups.push(openpt_model::Group {
            id,
            name: g.name.clone(),
            letter,
            members,
            edit: true,
            mix: true,
            active: true,
            color,
            attributes: vec!["volume".into(), "mute".into(), "solo".into(), "record".into()],
        });
        if let Some(tr) = vca.and_then(|v| s.track_mut(v)) {
            tr.mixer.vca_group = Some(id);
        }
    }
    let mut meters = p.meters.clone();
    meters.sort_by_key(|m| m.0);
    for (bar, num, den) in meters {
        let tick = s.tempo.bar_start_tick(i64::from(bar.max(1)));
        let _ = s.tempo.set_meter(tick, num, den);
    }
    for (at, bpm) in &p.tempos {
        let _ = s.tempo.set_tempo(i64::try_from(at / 1000).unwrap_or(0), *bpm);
    }
    let sr = s.sample_rate;
    let at = |x: openpt_ptx::Position, s: &Session| match x {
        openpt_ptx::Position::Ticks(t) => s.tempo.tick_to_samples(i64::try_from(t / 1000).unwrap_or(0), sr),
        openpt_ptx::Position::Samples(n) => i64::try_from(n).unwrap_or(0),
    };
    for m in &p.markers {
        let (start, end) = (at(m.start, &s), at(m.end, &s));
        let kind = if end > start { openpt_model::MarkerKind::Selection } else { openpt_model::MarkerKind::Marker };
        let id = s.add_marker(&m.name, kind, start, end);
        let taken = s.markers.iter().any(|x| x.number == u32::from(m.number));
        if let Some(x) = s.markers.iter_mut().find(|x| x.id == id) {
            x.color = m.color.and_then(|c| PTX_MARKER_COLORS.get(usize::from(c)).copied());
            if !taken {
                x.number = u32::from(m.number);
            }
        }
    }
    let mut media = Vec::new();
    ptx_clips(&mut s, &p, Path::new(path).parent().unwrap_or(Path::new(".")), &mut media);
    media.sort();
    media.dedup();
    if p.bit_depth == Some(16) {
        s.bit_depth = openpt_model::BitDepthSetting::Int16;
    }
    missing.sort();
    missing.dedup();
    if !missing.is_empty() {
        log::warn!("Pro Tools session: no VST3 found for {}", missing.join(", "));
    }
    Ok((s, media))
}

fn ptx_find_audio(
    session_dir: &Path,
    folder: Option<&str>,
    name: &str,
    found: &mut std::collections::HashMap<String, Option<PathBuf>>,
) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = vec![session_dir.join("Audio Files"), session_dir.to_path_buf()];
    if let Some(f) = folder {
        let key = f.to_string();
        if !found.contains_key(&key) {
            let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
            let mut roots: Vec<PathBuf> = vec![session_dir.to_path_buf()];
            roots.extend(session_dir.parent().map(Path::to_path_buf));
            if let Some(h) = &home {
                for sub in ["Downloads", "Documents", "Desktop", "Music"] {
                    roots.push(h.join(sub));
                }
            }
            let hit = roots.iter().find_map(|r| {
                let direct = r.join(f);
                if direct.is_dir() {
                    return Some(direct);
                }
                std::fs::read_dir(r).ok()?.flatten().map(|e| e.path().join(f)).find(|p| p.is_dir())
            });
            found.insert(key.clone(), hit);
        }
        if let Some(Some(d)) = found.get(&key) {
            let inner = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir());
            dirs.splice(0..0, std::iter::once(d.clone()).chain(inner));
        }
    }
    dirs.into_iter().map(|d| d.join(name)).find(|p| p.is_file())
}

fn ptx_clips(s: &mut Session, p: &openpt_ptx::PtxSession, session_dir: &Path, missing: &mut Vec<String>) {
    let rate = s.sample_rate.hz();
    let mut folders = std::collections::HashMap::new();
    let mut decoded: std::collections::HashMap<usize, Option<Arc<SourceAudio>>> = std::collections::HashMap::new();
    let mut sources: std::collections::HashMap<(usize, Option<usize>), SourceId> = std::collections::HashMap::new();
    let mut files = DecodedFiles::new();
    let mut audio = |s: &Session, file: usize, missing: &mut Vec<String>| -> Option<Arc<SourceAudio>> {
        decoded
            .entry(file)
            .or_insert_with(|| {
                let name = p.audio_files.get(file)?;
                let folder = p.audio_folders.get(file).cloned().flatten();
                let Some(path) = ptx_find_audio(session_dir, folder.as_deref(), name, &mut folders) else {
                    missing.push(name.clone());
                    return None;
                };
                let _ = s;
                decode_file(&mut files, &path, rate).inspect_err(|e| missing.push(e.clone())).ok()
            })
            .clone()
    };
    let tracks: Vec<(TrackId, String, usize)> =
        s.tracks.iter().filter(|t| t.kind == TrackKind::Audio).map(|t| (t.id, t.name.clone(), t.format.channels())).collect();
    for (tid, name, nch) in tracks {
        let mut placed: Vec<&openpt_ptx::Placement> = p.placements.iter().filter(|x| x.track == name).collect();
        placed.sort_by_key(|x| (x.start, x.channel));
        for first in placed.iter().filter(|x| x.channel == 0) {
            let Some(region) = p.regions.get(first.region) else { continue };
            let Some(file) = region.file else { continue };
            let right = (nch >= 2)
                .then(|| placed.iter().find(|x| x.channel == 1 && x.start == first.start).and_then(|x| p.regions.get(x.region)).and_then(|r| r.file))
                .flatten()
                .filter(|r| *r != file);
            let src = match sources.get(&(file, right)) {
                Some(id) => *id,
                None => {
                    let Some(left) = audio(s, file, missing) else { continue };
                    let buf = match right.and_then(|r| audio(s, r, missing)) {
                        Some(r) => {
                            let mut b = left.to_buffer();
                            b.channels.truncate(1);
                            b.channels.extend(r.channel(0).map(<[f32]>::to_vec));
                            b
                        }
                        None => left.to_buffer(),
                    };
                    let file_name = p.audio_files.get(file).cloned().unwrap_or_default();
                    let id = add_source_audio(s, &file_name, Arc::new(SourceAudio::new(buf)), None, FileFormat::Wav);
                    sources.insert((file, right), id);
                    id
                }
            };
            let start = i64::try_from(first.start).unwrap_or(0);
            let (offset, length) = (i64::try_from(region.offset).unwrap_or(0), i64::try_from(region.length).unwrap_or(0));
            let clip_name = region.name.trim_end_matches(".L").to_string();
            let cid = s.new_clip_id();
            if let Some(pl) = s.track_mut(tid).and_then(|t| t.playlist_mut()) {
                pl.clips.push(Clip::audio(cid, clip_name, src, offset, start, length));
                pl.sort();
            }
        }
    }
}
pub fn is_ptx_path(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|x| x.eq_ignore_ascii_case("ptx") || x.eq_ignore_ascii_case("ptxt"))
}

fn ptx_plugin(ins: &openpt_ptx::Insert, stereo: bool, vst3: &[openpt_vst3_host::Vst3Descriptor]) -> Option<String> {
    match (ins.manufacturer.as_str(), ins.product.as_str()) {
        ("Digi" | "Avid", "Trim") => return Some("trim".into()),
        ("Digi" | "Avid", "mdl3") => return Some("mod_delay".into()),
        _ => {}
    }
    let width_ok = |d: &&openpt_vst3_host::Vst3Descriptor| {
        let n = d.name.to_ascii_lowercase();
        if stereo { !n.ends_with(" mono") } else { !n.ends_with(" stereo") }
    };
    let pick =
        |c: Vec<&openpt_vst3_host::Vst3Descriptor>| -> Option<String> { c.iter().find(|d| width_ok(d)).or_else(|| c.first()).map(|d| d.id.clone()) };
    let code: String = format!("{}{}", ins.manufacturer, ins.product).bytes().map(|b| format!("{b:02X}")).collect();
    let by_code: Vec<&openpt_vst3_host::Vst3Descriptor> = vst3.iter().filter(|d| !d.is_instrument && d.class_id.contains(&code)).collect();
    if let Some(id) = pick(by_code) {
        return Some(id);
    }
    let norm = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
    let name = norm(ins.name.as_deref()?);
    let base =
        |d: &openpt_vst3_host::Vst3Descriptor| norm(d.name.trim_end_matches(" Stereo").trim_end_matches(" Mono").trim_end_matches(" Mono/Stereo"));
    let exact: Vec<&openpt_vst3_host::Vst3Descriptor> = vst3.iter().filter(|d| base(d) == name).collect();
    pick(exact)
}
