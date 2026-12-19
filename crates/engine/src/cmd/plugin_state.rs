use super::*;
use openpt_model::{INSERT_SLOTS, b64};
use serde_json::json;

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: "mix.insert_state",
        label: "Store Plugin State",
        menu: &[],
        shortcut: None,
        params: "{track, slot: 0..9 | \"a\"..\"j\" | \"instrument\", state: base64 | null} → {bytes}. Not undoable and not journaled (states can be large).",
        enabled: has_tracks,
        run: insert_state,
        journal: false,
        undoable: false,
        view: false,
    }]
}

const CMD: &str = "mix.insert_state";

fn slot_param(p: &Value) -> Result<Option<usize>> {
    let v = p.get("slot").ok_or_else(|| bad(CMD, "`slot` required"))?;
    if let Some(n) = v.as_u64() {
        return usize::try_from(n).ok().filter(|&n| n < INSERT_SLOTS).map(Some).ok_or_else(|| bad(CMD, "slot out of range"));
    }
    let s = v.as_str().map(|s| s.trim().to_ascii_lowercase()).ok_or_else(|| bad(CMD, "`slot` must be a number or a letter"))?;
    if s == "instrument" {
        return Ok(None);
    }
    match s.as_bytes() {
        [c @ b'a'..=b'z'] if usize::from(c - b'a') < INSERT_SLOTS => Ok(Some(usize::from(c - b'a'))),
        _ => s.parse::<usize>().ok().filter(|&n| n < INSERT_SLOTS).map(Some).ok_or_else(|| bad(CMD, "slot out of range")),
    }
}

fn insert_state(e: &mut Engine, p: &Value) -> Result<Value> {
    let t = track_param(e, CMD, p, "track")?.ok_or_else(|| bad(CMD, "`track` required"))?;
    let slot = slot_param(p)?;
    let state = match p.get("state") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(b64::decode(s).ok_or_else(|| bad(CMD, "`state` is not valid base64 (or is too large)"))?),
        Some(_) => return Err(bad(CMD, "`state` must be a base64 string or null")),
    };
    let s = e.session_mut();
    let tr = s.track_mut(t).ok_or_else(|| bad(CMD, "no track"))?;
    let ins = match slot {
        Some(i) => tr.mixer.inserts.get_mut(i).and_then(Option::as_mut),
        None => tr.instrument.as_mut(),
    }
    .ok_or_else(|| bad(CMD, "empty slot"))?;
    let n = state.as_ref().map_or(0, Vec::len);
    match state {
        Some(bytes) => ins.set_state_bytes(&bytes),
        None => ins.state = None,
    }
    Ok(json!({"bytes": n}))
}

impl Engine {
    pub fn store_plugin_states(&mut self, states: Vec<(TrackId, Option<usize>, String)>) -> usize {
        let insert = |t: &openpt_model::Track, slot: Option<usize>| match slot {
            Some(i) => t.mixer.inserts.get(i).and_then(Option::as_ref).map(|x| x.state.clone()),
            None => t.instrument.as_ref().map(|x| x.state.clone()),
        };
        let changed: Vec<_> = states
            .into_iter()
            .filter(|(t, slot, state)| {
                self.session().track(*t).and_then(|t| insert(t, *slot)).is_some_and(|old| old.as_deref() != Some(state.as_str()))
            })
            .collect();
        if changed.is_empty() {
            return 0;
        }
        let n = changed.len();
        let s = self.session_mut();
        for (t, slot, state) in changed {
            let Some(tr) = s.track_mut(t) else { continue };
            let ins = match slot {
                Some(i) => tr.mixer.inserts.get_mut(i).and_then(Option::as_mut),
                None => tr.instrument.as_mut(),
            };
            if let Some(ins) = ins {
                ins.state = Some(state);
            }
        }
        n
    }

    pub fn store_ara_edits(&mut self) -> bool {
        let edits = crate::io::ara_edits();
        let s = self.session();
        if edits.iter().all(|e| s.ara_archives.contains(e)) {
            return false;
        }
        crate::io::merge_ara_edits(self.session_mut(), edits);
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::Engine;
    use openpt_model::b64;
    use serde_json::json;

    #[test]
    fn stores_and_clears_state_without_undo() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({})).unwrap();
        let t = e.session().tracks[0].id.0;
        e.execute("mix.insert", &json!({"track": t, "plugin": "gain", "slot": 2})).unwrap();
        let undo_before = e.can_undo();
        let blob = b64::encode(b"\x00\x01plugin state\xff");
        let r = e.execute("mix.insert_state", &json!({"track": t, "slot": "c", "state": blob})).unwrap();
        assert_eq!(r["bytes"], 15);
        let ins = e.session().tracks[0].mixer.inserts[2].clone().unwrap();
        assert_eq!(ins.state_bytes().unwrap(), b"\x00\x01plugin state\xff");
        assert_eq!(e.can_undo(), undo_before, "not undoable");
        assert!(e.journal.iter().all(|(id, _)| id != "mix.insert_state"), "not journaled");
        let dir = std::env::temp_dir().join(format!("openpt-insert-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.openpt");
        e.execute("session.save", &json!({"path": path.to_string_lossy()})).unwrap();
        let mut f = Engine::default();
        f.execute("session.open", &json!({"path": path.to_string_lossy()})).unwrap();
        assert_eq!(f.session().tracks[0].mixer.inserts[2].as_ref().unwrap().state, ins.state);
        let _ = std::fs::remove_dir_all(&dir);
        e.execute("mix.insert_state", &json!({"track": t, "slot": 2, "state": null})).unwrap();
        assert_eq!(e.session().tracks[0].mixer.inserts[2].as_ref().unwrap().state, None);
    }

    #[test]
    fn a_batch_of_states_is_one_change_and_none_when_nothing_moved() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({})).unwrap();
        let t = e.session().tracks[0].id;
        for slot in 0..2 {
            e.execute("mix.insert", &json!({"track": t.0, "plugin": "gain", "slot": slot})).unwrap();
        }
        let states = || vec![(t, Some(0), b64::encode(b"one")), (t, Some(1), b64::encode(b"two")), (t, Some(5), b64::encode(b"empty slot"))];
        let before = e.revision;
        assert_eq!(e.store_plugin_states(states()), 2);
        assert_eq!(e.revision, before + 1);
        assert_eq!(e.session().tracks[0].mixer.inserts[1].as_ref().unwrap().state_bytes().unwrap(), b"two");
        assert_eq!(e.store_plugin_states(states()), 0);
        assert_eq!(e.revision, before + 1);
    }

    #[test]
    fn hostile_params_are_errors() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({})).unwrap();
        let t = e.session().tracks[0].id.0;
        e.execute("mix.insert", &json!({"track": t, "plugin": "gain", "slot": 0})).unwrap();
        for p in [
            json!({"track": t, "slot": 0, "state": "!!!"}),
            json!({"track": t, "slot": 0, "state": 5}),
            json!({"track": t, "slot": 1, "state": "AAAA"}),
            json!({"track": t, "slot": 99, "state": "AAAA"}),
            json!({"track": t, "slot": "instrument", "state": "AAAA"}),
            json!({"track": t, "slot": -1}),
            json!({"track": t}),
            json!({"track": 999, "slot": 0}),
            json!({"slot": 0}),
        ] {
            assert!(e.execute("mix.insert_state", &p).is_err(), "{p}");
        }
    }
}
