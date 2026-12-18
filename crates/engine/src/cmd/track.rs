use super::*;
use crate::cmd;
use openpt_model::{ChannelFormat, Group, GroupId, Playlist, Route, Session, Track, TrackHeight, TrackKind};
use serde_json::json;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "track.new",
            "New...",
            ["Track"],
            Some("Cmd+Shift+N"),
            "{count?: 1, format?: mono|stereo|5.1…, kind?: audio|aux|master|midi|instrument|vca|folder, name?, timebase?: samples|ticks, instrument?: plugin id, preset?: track preset path} or {rows: [those]}",
            always,
            new_track
        ),
        cmd!("track.group", "Group...", ["Track"], Some("Cmd+G"), "{name?, tracks?, edit?: true, mix?: true}", has_selection, group),
        cmd!("track.ungroup", "Delete Group", [], None, "{group: id|name}", always, delete_group),
        cmd!("track.group_toggle", "Toggle Group Active", [], None, "{group: id|name}", always, toggle_group),
        cmd!("track.group_color", "Group Color", [], None, "{group: id|name, color: [r,g,b]}", always, group_color),
        cmd!(
            "track.group_modify",
            "Modify Group...",
            [],
            None,
            "{group: id|name, tracks?: [track] (the whole membership), add?: [track], remove?: [track], name?, edit?: bool, mix?: bool}",
            always,
            group_modify
        ),
        cmd!(
            "track.duplicate",
            "Duplicate...",
            ["Track"],
            Some("Alt+Shift+D"),
            "{tracks?, playlists?: true, automation?: true, inserts?: true, sends?: true}",
            has_selection,
            duplicate
        ),
        cmd!("track.split_into_mono", "Split into Mono", ["Track"], None, "{tracks?}", has_selection, split_mono),
        cmd!("track.make_inactive", "Make Inactive", ["Track"], None, "{tracks?, inactive?: bool}", has_selection, |e, p| flag(
            e,
            p,
            "track.make_inactive",
            |t, v| t.inactive = v,
            |t| t.inactive
        )),
        cmd!(
            "track.move_to_new_folder",
            "Move to New Folder...",
            ["Track"],
            Some("Cmd+Alt+Shift+N"),
            "{tracks?, name?, routing?, route?} — routing: false makes a basic folder (no bus); route: false leaves the members' outputs alone",
            has_selection,
            move_to_folder
        ),
        cmd!("track.move_to_folder", "Move to Folder", [], None, "{tracks?, folder}", has_selection, move_into_folder),
        cmd!("track.remove_from_folder", "Remove from Folder", [], None, "{tracks?}", has_selection, remove_from_folder),
        cmd!(
            "track.change_width",
            "Change Track Width",
            ["Track", "Change Track Width"],
            None,
            "{tracks?, format: mono|stereo|…}",
            has_selection,
            change_width
        ),
        cmd!("track.delete", "Delete", ["Track"], None, "{tracks?}", has_selection, delete),
        cmd!("track.rename", "Rename Track", [], None, "{track, name}", has_tracks, rename),
        cmd!("track.comments", "Track Comments", [], None, "{track, comments}", has_tracks, comments),
        cmd!("track.color", "Track Color", [], None, "{tracks?, color: [r,g,b] | palette index}", has_selection, color),
        cmd!(
            noundo "track.height",
            "Track Height",
            [],
            None,
            "{tracks?, height: micro|mini|small|medium|large|jumbo|extreme | points}",
            has_selection,
            height
        ),
        cmd!("track.height_up", "Increase Track Height", [], Some("Ctrl+Up"), "{tracks?} — one preset taller", has_selection, |e, p| height_step(
            e, p, true
        )),
        cmd!("track.height_down", "Decrease Track Height", [], Some("Ctrl+Down"), "{tracks?} — one preset shorter", has_selection, |e, p| {
            height_step(e, p, false)
        }),
        cmd!(noundo "track.view", "Track View", [], None, "{tracks?, view: waveform|blocks|notes|volume|pan|mute|<automation id>}", has_selection, view),
        cmd!("track.hide", "Hide Track", [], None, "{tracks?, hidden?: bool}", has_selection, |e, p| flag(
            e,
            p,
            "track.hide",
            |t, v| t.hidden = v,
            |t| t.hidden
        )),
        cmd!("track.pin", "Pin Track", [], None, "{tracks?}", has_selection, |e, p| flag(e, p, "track.pin", |t, v| t.pinned = v, |t| t.pinned)),
        cmd!(
            "track.move",
            "Move Track",
            [],
            None,
            "{track, to: index} or {tracks, gap: index} (several tracks, kept in order, before that position)",
            has_tracks,
            move_track
        ),
        cmd!(
            "mix.route_to_track",
            "Route to Track",
            [],
            None,
            "{tracks?, dest: track, send_slot?} — output (or a send) to an existing track's input bus, made when it has none",
            has_selection,
            route_to_track
        ),
        cmd!(
            "track.playlist_step",
            "Previous/Next Playlist",
            [],
            None,
            "{tracks?, direction: -1|1} — the main playlist becomes the previous or next one",
            has_selection,
            |e, p| {
                let tracks = tracks_required(e, "track.playlist_step", p)?;
                let dir: i64 = if i64_or(p, "direction", 1) < 0 { -1 } else { 1 };
                let s = e.session_mut();
                for t in &tracks {
                    if let Some(tr) = s.track_mut(*t) {
                        let n = tr.playlists.len() as i64;
                        if n > 1 {
                            tr.active_playlist = (tr.active_playlist as i64 + dir).rem_euclid(n) as usize;
                        }
                    }
                }
                Ok(json!({"tracks": tracks.len()}))
            }
        ),
        cmd!(
            "track.view_toggle",
            "Toggle Track View",
            [],
            None,
            "{tracks?} — between the clips view (waveform or notes) and volume automation",
            always,
            |e, p| {
                let mut tracks = tracks_param(e, "track.view_toggle", p)?;
                if tracks.is_empty() {
                    tracks = e.session().tracks.iter().map(|t| t.id).collect();
                }
                let s = e.session_mut();
                for t in &tracks {
                    if let Some(tr) = s.track_mut(*t) {
                        let clips_view = if tr.kind.is_midi() { "notes" } else { "waveform" };
                        if !tr.kind.has_playlist() {
                            continue;
                        }
                        tr.view = if tr.view == clips_view { "volume".into() } else { clips_view.into() };
                    }
                }
                Ok(json!({"tracks": tracks.len()}))
            }
        ),
        cmd!(
            "track.freeze",
            "Freeze",
            ["Track"],
            None,
            "{tracks?, value?: bool} — renders each track through its inserts and plays that instead (Unfreeze when they all are)",
            has_selection,
            freeze
        ),
        cmd!("track.commit", "Commit...", ["Track"], Some("Alt+Shift+C"), "{tracks?}", has_selection, commit),
        cmd!("track.bounce", "Bounce...", ["Track"], Some("Cmd+Alt+Shift+B"), "{tracks?}", has_selection, commit),
        cmd!("track.bypass_inserts", "All", ["Track", "Bypass Inserts"], None, "{tracks?, bypass?: bool}", has_selection, bypass_inserts),
        cmd!("track.mute_sends", "All", ["Track", "Mute Sends"], None, "{tracks?, mute?: bool}", has_selection, mute_sends),
        cmd!("track.set_record_to_input_only", "Set Record Tracks to Input Only", ["Track"], Some("Alt+K"), "{}", always, |e, _| {
            let s = e.session_mut();
            let mut n = 0;
            for t in &mut s.tracks {
                if t.mixer.record_arm {
                    t.mixer.input_monitor = true;
                    n += 1;
                }
            }
            Ok(json!({"tracks": n}))
        }),
        cmd!(noundo "track.scroll_to", "Scroll to Track...", ["Track"], Some("Cmd+Alt+F"), "{track}", has_tracks, |e, p| {
            let t = track_param(e, "track.scroll_to", p, "track")?.ok_or_else(|| bad("track.scroll_to", "`track` required"))?;
            let s = e.session_mut();
            s.edit.selected_tracks = vec![t];
            Ok(json!({"track": t}))
        }),
        cmd!("track.clear_clip_indicators", "Clear All Clip Indicators", ["Track"], Some("Alt+C"), "{}", always, |_, _| Ok(json!({"cleared": true}))),
        cmd!("track.clear_trim_automation", "Clear Trim Automation", ["Track"], None, "{tracks?}", has_selection, super::track_more::clear_trim),
        cmd!("track.create_click", "Create Click Track", ["Track"], None, "{}", always, create_click),
        cmd!("track.playlist_new", "New Playlist", [], None, "{track?, name?}", has_selection, |e, p| new_playlist(e, p, false)),
        cmd!("track.playlist_duplicate", "Duplicate Playlist", [], None, "{track?, name?}", has_selection, |e, p| new_playlist(e, p, true)),
        cmd!("track.playlist_select", "Select Playlist", [], None, "{track?, index | name}", has_selection, select_playlist),
        cmd!("track.playlist_delete_unused", "Delete Unused Playlists", [], None, "{track?}", has_selection, |e, p| {
            let tracks = tracks_required(e, "track.playlist_delete_unused", p)?;
            let s = e.session_mut();
            let mut n = 0;
            for t in tracks {
                if let Some(tr) = s.track_mut(t)
                    && let Some(active) = tr.playlists.get(tr.active_playlist).cloned()
                {
                    n += tr.playlists.len() - 1;
                    tr.playlists = vec![active];
                    tr.active_playlist = 0;
                }
            }
            Ok(json!({"deleted": n}))
        }),
        cmd!(noundo "track.folder_toggle", "Open/Close Folder", [], None, "{track, open?: bool}", has_tracks, |e, p| {
            let t = track_param(e, "track.folder_toggle", p, "track")?.ok_or_else(|| bad("track.folder_toggle", "`track` required"))?;
            let v = p.get("open").and_then(Value::as_bool);
            let s = e.session_mut();
            let tr = s.track_mut(t).ok_or_else(|| bad("track.folder_toggle", "no track"))?;
            tr.folder_open = v.unwrap_or(!tr.folder_open);
            Ok(json!({"open": tr.folder_open}))
        }),
        cmd!("track.vca", "Assign to VCA", [], None, "{tracks?, vca: VCA track id|name | null}", has_selection, |e, p| {
            let tracks = tracks_required(e, "track.vca", p)?;
            let vca = match p.get("vca") {
                Some(Value::Null) => None,
                _ => track_param(e, "track.vca", p, "vca")?,
            };
            if let Some(v) = vca
                && e.session().track(v).is_none_or(|t| t.kind != TrackKind::Vca)
            {
                return Err(bad("track.vca", "`vca` must be a VCA Master track"));
            }
            if let Some(v) = vca
                && e.session().track(v).is_some_and(|t| t.mixer.vca_group.is_some())
            {
                return Err(bad("track.vca", "this VCA controls a group: change the group's members instead"));
            }
            if let Some(v) = vca
                && tracks.iter().any(|t| vca_loops(e.session(), *t, v))
            {
                return Err(bad("track.vca", "a VCA cannot control itself, even through another VCA"));
            }
            let s = e.session_mut();
            for t in &tracks {
                if let Some(tr) = s.track_mut(*t) {
                    tr.mixer.vca = vca.map(|v| v.0);
                }
            }
            Ok(json!({"vca": vca}))
        }),
        cmd!("track.vca_group", "VCA Group", [], None, "{vca: VCA track id|name, group: group id|name|letter | null}", has_tracks, |e, p| {
            const CMD: &str = "track.vca_group";
            let v = track_param(e, CMD, p, "vca")?.ok_or_else(|| bad(CMD, "`vca` required"))?;
            if e.session().track(v).is_none_or(|t| t.kind != TrackKind::Vca) {
                return Err(bad(CMD, "`vca` must be a VCA Master track"));
            }
            let group = match p.get("group") {
                None | Some(Value::Null) => None,
                _ => Some(find_group(e, p, CMD)?),
            };
            if let Some(g) = group
                && e.session().group(g).is_some_and(|g| g.members.iter().any(|t| *t != v && vca_loops(e.session(), *t, v)))
            {
                return Err(bad(CMD, "this group holds a VCA that controls this one: a VCA cannot control itself"));
            }
            let s = e.session_mut();
            if let Some(tr) = s.track_mut(v) {
                tr.mixer.vca_group = group;
            }
            if let Some(gr) = group.and_then(|g| s.groups.iter_mut().find(|x| x.id == g)) {
                gr.members.retain(|m| *m != v);
            }
            for tr in &mut s.tracks {
                if tr.mixer.vca == Some(v.0) {
                    tr.mixer.vca = None;
                }
            }
            Ok(json!({"members": s.vca_members(v).len()}))
        }),
        cmd!(
            "track.playlist_promote",
            "Promote to Main Playlist",
            [],
            None,
            "{track, playlist: index, start?, end?} (copy that range from an alternate playlist into the active one)",
            has_tracks,
            |e, p| {
                let t = track_param(e, "track.playlist_promote", p, "track")?.ok_or_else(|| bad("track.playlist_promote", "`track` required"))?;
                let idx =
                    p.get("playlist").and_then(Value::as_u64).ok_or_else(|| bad("track.playlist_promote", "`playlist` index required"))? as usize;
                let r = range_param(e, "track.playlist_promote", p)?;
                if r.is_empty() {
                    return Err(bad("track.playlist_promote", "give `start` and `end`"));
                }
                let s = e.session_mut();
                let (src, active) = {
                    let tr = s.track(t).ok_or_else(|| bad("track.playlist_promote", "no track"))?;
                    (tr.playlists.get(idx).cloned().ok_or_else(|| bad("track.playlist_promote", "no such playlist"))?, tr.active_playlist)
                };
                if idx == active {
                    return Err(bad("track.playlist_promote", "that playlist is already active"));
                }
                if let Some(tr) = s.track_mut(t) {
                    tr.active_playlist = idx;
                }
                let clips = crate::edit::copy_range(s, t, r);
                if let Some(tr) = s.track_mut(t) {
                    tr.active_playlist = active;
                }
                let _ = src;
                let ids = crate::edit::paste(s, t, r.start, &clips, r.len(), false).unwrap_or_default();
                Ok(json!({"clips": ids}))
            }
        ),
        cmd!("track.input", "Track Input", [], None, "{tracks?, input: none|bus name|hardware name}", has_selection, |e, p| route(e, p, true)),
        cmd!("track.output", "Track Output", [], None, "{tracks?, output: main|none|bus name}", has_selection, |e, p| route(e, p, false)),
        cmd!("track.timebase", "Track Timebase", [], None, "{tracks?, ticks: bool}", has_selection, |e, p| flag(
            e,
            p,
            "track.timebase",
            |t, v| t.ticks_timebase = v,
            |t| t.ticks_timebase
        )),
        cmd!(
            "track.elastic",
            "Elastic Audio",
            [],
            None,
            "{tracks?, algorithm?: polyphonic|rhythmic|monophonic|varispeed|x-form|none}",
            has_selection,
            |e, p| {
                let tracks = tracks_required(e, "track.elastic", p)?;
                let alg = str_param(p, "algorithm").filter(|a| *a != "none").map(str::to_string);
                let s = e.session_mut();
                for t in tracks {
                    if let Some(tr) = s.track_mut(t) {
                        tr.elastic = alg.clone();
                    }
                }
                Ok(json!({"algorithm": alg}))
            }
        ),
        cmd!("track.midi_channel", "MIDI Channel", [], None, "{tracks?, channel: 1..16 | 'omni' | null}", has_selection, midi_channel),
        cmd!("track.midi_input", "MIDI Input", [], None, "{tracks?, from: track | null, plugins?: bool}", has_selection, midi_input),
    ]
}

fn midi_input(e: &mut Engine, p: &Value) -> Result<Value> {
    let id = "track.midi_input";
    let tracks = tracks_required(e, id, p)?;
    let from = match track_param(e, id, p, "from")? {
        Some(src) if tracks.contains(&src) => return Err(bad(id, "a track cannot feed itself")),
        Some(src) if p.get("plugins").and_then(Value::as_bool).unwrap_or(false) => Some(openpt_model::MidiFrom::Plugins(src)),
        Some(src) => Some(openpt_model::MidiFrom::Track(src)),
        None => None,
    };
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t).filter(|tr| tr.kind.is_midi()) {
            tr.midi_from = from;
        }
    }
    Ok(json!({}))
}

fn midi_channel(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.midi_channel", p)?;
    let channel: Option<u8> = match p.get("channel") {
        Some(v) if v.is_null() => None,
        Some(Value::String(s)) if s.eq_ignore_ascii_case("omni") || s.eq_ignore_ascii_case("all") => None,
        Some(Value::String(s)) => {
            let n: u8 = s.parse().map_err(|_| bad("track.midi_channel", format!("invalid channel `{s}`")))?;
            if !(1..=16).contains(&n) {
                return Err(bad("track.midi_channel", "channel must be 1..16 or omni"));
            }
            Some(n - 1)
        }
        Some(Value::Number(n)) => {
            let num = n.as_i64().ok_or_else(|| bad("track.midi_channel", "invalid channel number"))?;
            if num == 0 {
                None
            } else if (1..=16).contains(&num) {
                Some((num - 1) as u8)
            } else {
                return Err(bad("track.midi_channel", "channel must be 1..16 or 0/omni"));
            }
        }
        _ => None,
    };
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            tr.midi_channel = channel;
        }
    }
    Ok(json!({"channel": channel.map(|c| c + 1)}))
}

fn new_track(e: &mut Engine, p: &Value) -> Result<Value> {
    if let Some(rows) = p.get("rows").and_then(Value::as_array) {
        let mut all = Vec::new();
        for r in rows {
            let v = new_track(e, r)?;
            all.extend(v["tracks"].as_array().cloned().unwrap_or_default());
        }
        return Ok(json!({"tracks": all}));
    }
    if let Some(path) = str_param(p, "preset").filter(|x| !x.trim().is_empty()) {
        let preset = super::track_more::read_preset(path)?;
        let mut row = p.clone();
        if let Some(obj) = row.as_object_mut() {
            obj.remove("preset");
            for (key, from) in [("kind", "kind"), ("format", "width"), ("name", "name")] {
                if obj.get(key).and_then(Value::as_str).is_none_or(|x| x.trim().is_empty())
                    && let Some(v) = preset.get(from).and_then(Value::as_str)
                {
                    obj.insert(key.into(), json!(v));
                }
            }
        }
        let made = new_track(e, &row)?;
        let tracks = made["tracks"].clone();
        super::track_more::load_preset(e, &json!({"path": path, "tracks": tracks}))?;
        return Ok(made);
    }
    let count = i64_or(p, "count", 1).clamp(1, 128);
    let kind = match str_param(p, "kind") {
        Some(k) => TrackKind::from_id(k).ok_or_else(|| bad("track.new", format!("unknown kind `{k}`")))?,
        None => TrackKind::Audio,
    };
    let default_fmt = if matches!(kind, TrackKind::Master | TrackKind::Aux | TrackKind::Instrument | TrackKind::Folder) {
        ChannelFormat::Stereo
    } else {
        ChannelFormat::Mono
    };
    let format = match str_param(p, "format") {
        Some(f) => ChannelFormat::from_id(f).ok_or_else(|| bad("track.new", format!("unknown format `{f}`")))?,
        None => default_fmt,
    };
    let name = str_param(p, "name").map(str::to_string);
    let ticks = str_param(p, "timebase").map(|t| t == "ticks");
    let instrument = str_param(p, "instrument").map(str::to_string);
    let s = e.session_mut();
    let mut ids = Vec::new();
    let after = last_selected_index(s);
    for _ in 0..count {
        let id = s.add_track(kind, format, name.as_deref());
        if let Some(t) = s.track_mut(id) {
            if let Some(tb) = ticks {
                t.ticks_timebase = tb;
            }
            if kind == TrackKind::Instrument {
                t.instrument = Some(openpt_model::Insert::new(instrument.clone().unwrap_or_else(|| "subtractive_synth".into())));
            }
        }
        if kind == TrackKind::Folder {
            let folder_name = s.track(id).map(|track| track.name.clone()).unwrap_or_else(|| "Folder".into());
            let bus_name = unique_folder_bus_name(s, &folder_name, None);
            let bus = s.add_bus(&bus_name, format);
            if let Some(track) = s.track_mut(id) {
                track.mixer.input = Route::Bus(bus);
            }
        }
        ids.push(id);
    }
    place_after(s, &ids, after);
    s.edit.selected_tracks = ids.clone();
    Ok(json!({"tracks": ids}))
}

pub(crate) fn last_selected_index(s: &openpt_model::Session) -> Option<usize> {
    s.edit.selected_tracks.iter().filter_map(|t| s.track_index(*t)).max()
}

pub(crate) fn place_after(s: &mut openpt_model::Session, ids: &[TrackId], after: Option<usize>) {
    let Some(after) = after else { return };
    let moved: Vec<_> = ids.iter().filter_map(|id| s.track_index(*id).map(|i| s.tracks.remove(i))).collect();
    let at = (after + 1).min(s.tracks.len());
    for (k, t) in moved.into_iter().enumerate() {
        s.tracks.insert(at + k, t);
    }
}

fn group(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.group", p)?;
    let s = e.session_mut();
    let id = GroupId(s.alloc());
    let letter = (b'a'..=b'z').map(char::from).find(|c| !s.groups.iter().any(|g| g.letter == *c)).unwrap_or('z');
    let name = str_param(p, "name").map_or_else(|| format!("Group {}", s.groups.len() + 1), str::to_string);
    let color = s.next_track_color();
    s.groups.push(Group {
        id,
        name,
        letter,
        members: tracks,
        edit: bool_or(p, "edit", true),
        mix: bool_or(p, "mix", true),
        active: true,
        color,
        attributes: vec!["volume".into(), "mute".into(), "solo".into(), "record".into()],
    });
    Ok(json!({"group": id}))
}

fn vca_loops(s: &openpt_model::Session, t: TrackId, v: TrackId) -> bool {
    t == v || s.track(v).is_some_and(|vt| s.vca_masters(vt).iter().any(|m| m.id == t))
}

fn find_group(e: &Engine, p: &Value, cmd: &str) -> Result<GroupId> {
    let s = e.session();
    let g = match (p.get("group").and_then(Value::as_u64), str_param(p, "group")) {
        (Some(n), _) => s.groups.iter().find(|g| g.id.0 == n),
        (_, Some(name)) => s.groups.iter().find(|g| g.name == name || g.letter.to_string() == name),
        _ => None,
    };
    g.map(|g| g.id).ok_or_else(|| bad(cmd, "unknown `group`"))
}

fn delete_group(e: &mut Engine, p: &Value) -> Result<Value> {
    let g = find_group(e, p, "track.ungroup")?;
    e.session_mut().groups.retain(|x| x.id != g);
    Ok(json!({}))
}

fn toggle_group(e: &mut Engine, p: &Value) -> Result<Value> {
    let g = find_group(e, p, "track.group_toggle")?;
    let s = e.session_mut();
    let mut active = false;
    if let Some(gr) = s.groups.iter_mut().find(|x| x.id == g) {
        gr.active = !gr.active;
        active = gr.active;
    }
    Ok(json!({"active": active}))
}

fn group_modify(e: &mut Engine, p: &Value) -> Result<Value> {
    let g = find_group(e, p, "track.group_modify")?;
    let list = |k: &str| -> Vec<openpt_model::TrackId> {
        p.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).map(openpt_model::TrackId).collect()).unwrap_or_default()
    };
    let (add, remove) = (list("add"), list("remove"));
    let s = e.session_mut();
    let order: Vec<openpt_model::TrackId> = s.tracks.iter().map(|t| t.id).collect();
    let Some(gr) = s.groups.iter_mut().find(|x| x.id == g) else { return Err(bad("track.group_modify", "unknown `group`")) };
    if p.get("tracks").is_some() {
        gr.members = list("tracks").into_iter().filter(|t| order.contains(t)).collect();
    }
    if let Some(n) = str_param(p, "name").filter(|n| !n.trim().is_empty()) {
        gr.name = n.to_string();
    }
    gr.edit = bool_or(p, "edit", gr.edit);
    gr.mix = bool_or(p, "mix", gr.mix);
    for t in add.into_iter().filter(|t| order.contains(t)) {
        if !gr.members.contains(&t) {
            gr.members.push(t);
        }
    }
    gr.members.retain(|t| !remove.contains(t));
    gr.members.sort_by_key(|t| order.iter().position(|o| o == t).unwrap_or(usize::MAX));
    Ok(json!({"members": gr.members}))
}

fn group_color(e: &mut Engine, p: &Value) -> Result<Value> {
    let g = find_group(e, p, "track.group_color")?;
    let Some(c) = rgb_param(p) else { return Err(bad("track.group_color", "`color` must be [r,g,b]")) };
    if let Some(gr) = e.session_mut().groups.iter_mut().find(|x| x.id == g) {
        gr.color = c;
    }
    Ok(json!({"color": c}))
}

fn rgb_param(p: &Value) -> Option<[u8; 3]> {
    let a = p.get("color")?.as_array().filter(|a| a.len() == 3)?;
    let g = |i: usize| a.get(i).and_then(Value::as_u64).unwrap_or(0).min(255) as u8;
    Some([g(0), g(1), g(2)])
}

fn duplicate(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.duplicate", p)?;
    let (pl, auto, ins, snd) =
        (bool_or(p, "playlists", true), bool_or(p, "automation", true), bool_or(p, "inserts", true), bool_or(p, "sends", true));
    let s = e.session_mut();
    let mut out = Vec::new();
    for t in tracks {
        let Some(idx) = s.track_index(t) else { continue };
        let Some(mut nt) = s.tracks.get(idx).cloned() else { continue };
        nt.id = openpt_model::TrackId(s.alloc());
        nt.name = s.unique_track_name(&format!("{}.dup", nt.name));
        if !pl {
            for p in &mut nt.playlists {
                p.clips.clear();
            }
        } else {
            for p in &mut nt.playlists {
                for c in &mut p.clips {
                    c.id = s.new_clip_id();
                }
            }
        }
        if !auto {
            nt.automation.clear();
        }
        if !ins {
            nt.mixer.inserts.iter_mut().for_each(|i| *i = None);
        }
        if !snd {
            nt.mixer.sends.iter_mut().for_each(|i| *i = None);
        }
        out.push(nt.id);
        s.tracks.insert((idx + 1).min(s.tracks.len()), nt);
    }
    s.edit.selected_tracks = out.clone();
    Ok(json!({"tracks": out}))
}

fn split_mono(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.split_into_mono", p)?;
    let s = e.session_mut();
    let mut out = Vec::new();
    let mut mono: std::collections::HashMap<(openpt_model::SourceId, usize), openpt_model::SourceId> = std::collections::HashMap::new();
    for t in tracks {
        let Some(src) = s.track(t).cloned() else { continue };
        if src.channels() < 2 || src.kind != TrackKind::Audio {
            continue;
        }
        for ch in 0..src.channels() {
            let suffix = match (src.channels(), ch) {
                (2, 0) => "L".to_string(),
                (2, 1) => "R".to_string(),
                _ => format!("{}", ch + 1),
            };
            let id = s.add_track(TrackKind::Audio, ChannelFormat::Mono, Some(&format!("{}.{suffix}", src.name)));
            let mut clips = src.clips().to_vec();
            for c in &mut clips {
                c.id = s.new_clip_id();
                c.name = format!("{}.{suffix}", c.name);
                if let openpt_model::ClipContent::Audio { source, .. } = &mut c.content
                    && let Some(m) = mono_source(s, &mut mono, *source, ch, &suffix)
                {
                    *source = m;
                }
            }
            if let (Some(from), Some(at)) = (s.track_index(id), s.track_index(src.id)) {
                let nt = s.tracks.remove(from);
                s.tracks.insert((at + 1 + ch).min(s.tracks.len()), nt);
            }
            if let Some(tr) = s.track_mut(id) {
                tr.folder = src.folder;
                tr.mixer.pan = vec![if ch == 0 { -1.0 } else { 1.0 }];
                tr.comments = format!("source_channel={ch}");
                if let Some(pl) = tr.playlist_mut() {
                    pl.clips = clips;
                }
            }
            out.push(id);
        }
    }
    Ok(json!({"tracks": out}))
}

fn mono_source(
    s: &mut Session,
    cache: &mut std::collections::HashMap<(openpt_model::SourceId, usize), openpt_model::SourceId>,
    id: openpt_model::SourceId,
    ch: usize,
    suffix: &str,
) -> Option<openpt_model::SourceId> {
    if let Some(m) = cache.get(&(id, ch)) {
        return Some(*m);
    }
    let audio = s.pool.get(id)?.clone();
    if audio.num_channels() < 2 {
        return None;
    }
    let data = audio.channel(ch % audio.num_channels())?.to_vec();
    let info = s.sources.iter().find(|x| x.id == id)?.clone();
    let buf = openpt_audio_io::AudioBuffer { sample_rate: audio.sample_rate(), channels: vec![data] };
    let m = crate::io::add_source(s, &format!("{}.{suffix}", info.name), buf, None, info.format);
    if let Some(x) = s.sources.iter_mut().find(|x| x.id == m) {
        x.time_reference = info.time_reference;
    }
    cache.insert((id, ch), m);
    Some(m)
}

fn flag(e: &mut Engine, p: &Value, cmd: &str, set: fn(&mut openpt_model::Track, bool), get: fn(&openpt_model::Track) -> bool) -> Result<Value> {
    let tracks = tracks_required(e, cmd, p)?;
    let explicit = p.get("inactive").or_else(|| p.get("hidden")).or_else(|| p.get("value")).or_else(|| p.get("ticks")).and_then(Value::as_bool);
    let s = e.session_mut();
    let target = explicit.unwrap_or_else(|| !tracks.iter().all(|t| s.track(*t).is_some_and(get)));
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            set(tr, target);
        }
    }
    Ok(json!({"value": target, "tracks": tracks}))
}

fn unique_folder_bus_name(s: &Session, base: &str, own: Option<openpt_model::BusId>) -> String {
    for suffix in 1..=s.busses.len().saturating_add(2) {
        let candidate = if suffix == 1 { base.to_string() } else { format!("{base} {suffix}") };
        if !s.busses.iter().any(|bus| bus.name == candidate && Some(bus.id) != own) {
            return candidate;
        }
    }
    format!("{base} {}", s.busses.len().saturating_add(3))
}

fn move_to_folder(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.move_to_new_folder", p)?;
    let name = str_param(p, "name").map(str::to_string);
    let (routing, route) = (bool_or(p, "routing", true), bool_or(p, "route", true));
    let s = e.session_mut();
    let first_idx = tracks.iter().filter_map(|t| s.track_index(*t)).min().unwrap_or(0);
    let fid = s.add_track(TrackKind::Folder, ChannelFormat::Stereo, Some(name.as_deref().unwrap_or("Folder")));
    if let Some(i) = s.track_index(fid) {
        let f = s.tracks.remove(i);
        s.tracks.insert(first_idx.min(s.tracks.len()), f);
    }
    let bus = routing.then(|| {
        let fname = s.track(fid).map(|x| x.name.clone()).unwrap_or_else(|| "Folder".into());
        let bus_name = unique_folder_bus_name(s, &fname, None);
        s.add_bus(&bus_name, ChannelFormat::Stereo)
    });
    if let Some(f) = s.track_mut(fid) {
        f.mixer.input = bus.map_or(Route::None, Route::Bus);
    }
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            tr.folder = Some(fid);
            if let Some(bus) = bus.filter(|_| route)
                && tr.mixer.output == Route::Main
            {
                tr.mixer.output = Route::Bus(bus);
            }
        }
    }
    place_under(s, fid, &tracks);
    Ok(json!({"folder": fid, "bus": bus}))
}

fn in_folder(s: &Session, track: TrackId, folder: TrackId) -> bool {
    let mut current = s.track(track).and_then(|track| track.folder);
    for _ in 0..64 {
        match current {
            Some(parent) if parent == folder => return true,
            Some(parent) => current = s.track(parent).and_then(|track| track.folder),
            None => return false,
        }
    }
    false
}

pub(crate) fn place_under(s: &mut Session, folder: TrackId, tracks: &[TrackId]) {
    let moved: Vec<_> = s
        .tracks
        .iter()
        .filter(|track| track.id != folder && (tracks.contains(&track.id) || tracks.iter().any(|root| in_folder(s, track.id, *root))))
        .cloned()
        .collect();
    let moved_ids: Vec<_> = moved.iter().map(|track| track.id).collect();
    s.tracks.retain(|track| !moved_ids.contains(&track.id));
    let ids: Vec<TrackId> = s.tracks.iter().map(|track| track.id).collect();
    let Some(folder_index) = ids.iter().position(|track| *track == folder) else { return };
    let mut insert_at = folder_index + 1;
    while ids.get(insert_at).is_some_and(|track| in_folder(s, *track, folder)) {
        insert_at += 1;
    }
    for (offset, track) in moved.into_iter().enumerate() {
        s.tracks.insert((insert_at + offset).min(s.tracks.len()), track);
    }
}

fn folder_bus(s: &Session, folder: TrackId) -> Option<Route> {
    s.track(folder).map(|folder| folder.mixer.input.clone()).filter(|route| matches!(route, Route::Bus(_)))
}

fn root_tracks(s: &Session, tracks: Vec<TrackId>) -> Vec<TrackId> {
    tracks.iter().copied().filter(|track| !tracks.iter().any(|root| root != track && in_folder(s, *track, *root))).collect()
}

fn move_into_folder(e: &mut Engine, p: &Value) -> Result<Value> {
    let folder = track_param(e, "track.move_to_folder", p, "folder")?.ok_or_else(|| bad("track.move_to_folder", "`folder` required"))?;
    let tracks = tracks_required(e, "track.move_to_folder", p)?;
    let session = e.session_mut();
    if !session.track(folder).is_some_and(Track::is_folder) {
        return Err(bad("track.move_to_folder", "`folder` is not a folder track"));
    }
    let tracks: Vec<TrackId> = tracks.into_iter().filter(|track| *track != folder && !in_folder(session, folder, *track)).collect();
    let tracks = root_tracks(session, tracks);
    if tracks.is_empty() {
        return Err(bad("track.move_to_folder", "nothing to move into that folder"));
    }
    let bus = folder_bus(session, folder);
    for track in &tracks {
        let old_bus = session.track(*track).and_then(|track| track.folder).and_then(|parent| folder_bus(session, parent));
        if let Some(moved) = session.track_mut(*track) {
            moved.folder = Some(folder);
            if let Some(bus) = &bus
                && (moved.mixer.output == Route::Main || Some(&moved.mixer.output) == old_bus.as_ref())
            {
                moved.mixer.output = bus.clone();
            }
        }
    }
    place_under(session, folder, &tracks);
    Ok(json!({"folder": folder, "moved": tracks.len()}))
}

fn remove_from_folder(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.remove_from_folder", p)?;
    let session = e.session_mut();
    let tracks = root_tracks(session, tracks);
    let mut removed = 0;
    for track in &tracks {
        let Some(folder) = session.track(*track).and_then(|track| track.folder) else { continue };
        let bus = folder_bus(session, folder);
        let parent = session.track(folder).and_then(|folder| folder.folder);
        let parent_bus = parent.and_then(|parent| folder_bus(session, parent));
        if let Some(moved) = session.track_mut(*track) {
            moved.folder = parent;
            if bus.as_ref() == Some(&moved.mixer.output) {
                moved.mixer.output = parent_bus.unwrap_or(Route::Main);
            }
            removed += 1;
        }
        let moved: Vec<_> =
            session.tracks.iter().filter(|candidate| candidate.id == *track || in_folder(session, candidate.id, *track)).cloned().collect();
        let moved_ids: Vec<_> = moved.iter().map(|candidate| candidate.id).collect();
        session.tracks.retain(|candidate| !moved_ids.contains(&candidate.id));
        if let Some(folder_index) = session.track_index(folder) {
            let mut insert_at = folder_index + 1;
            while session.tracks.get(insert_at).is_some_and(|candidate| in_folder(session, candidate.id, folder)) {
                insert_at += 1;
            }
            for (offset, moved) in moved.into_iter().enumerate() {
                session.tracks.insert((insert_at + offset).min(session.tracks.len()), moved);
            }
        }
    }
    Ok(json!({"removed": removed}))
}

fn change_width(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.change_width", p)?;
    let f = str_param(p, "format").and_then(ChannelFormat::from_id).ok_or_else(|| bad("track.change_width", "`format` required"))?;
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            tr.format = f;
            tr.mixer.pan = openpt_model::Mixer::new(f).pan;
        }
        if let Some(Route::Bus(b)) = s.track(*t).filter(|tr| tr.kind == TrackKind::Folder).and_then(|_| folder_bus(s, *t))
            && let Some(bus) = s.busses.iter_mut().find(|x| x.id == b)
        {
            bus.format = f;
        }
    }
    Ok(json!({"format": f}))
}

fn delete(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.delete", p)?;
    let s = e.session_mut();
    let mut promoted = Vec::new();
    for child in &s.tracks {
        if tracks.contains(&child.id) {
            continue;
        }
        let Some(folder) = child.folder.filter(|folder| tracks.contains(folder)) else { continue };
        let mut parent = s.track(folder).and_then(|folder| folder.folder);
        for _ in 0..64 {
            match parent {
                Some(candidate) if tracks.contains(&candidate) => parent = s.track(candidate).and_then(|folder| folder.folder),
                _ => break,
            }
        }
        promoted.push((child.id, folder_bus(s, folder), parent, parent.and_then(|parent| folder_bus(s, parent))));
    }
    for (child, old_bus, parent, parent_bus) in promoted {
        if let Some(child) = s.track_mut(child) {
            child.folder = parent;
            if old_bus.as_ref() == Some(&child.mixer.output) {
                child.mixer.output = parent_bus.unwrap_or(Route::Main);
            }
        }
    }
    s.tracks.retain(|t| !tracks.contains(&t.id));
    s.edit.selected_tracks.retain(|t| !tracks.contains(t));
    for g in &mut s.groups {
        g.members.retain(|t| !tracks.contains(t));
    }
    Ok(json!({"deleted": tracks.len()}))
}

fn rename(e: &mut Engine, p: &Value) -> Result<Value> {
    let t = track_param(e, "track.rename", p, "track")?.ok_or_else(|| bad("track.rename", "`track` required"))?;
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad("track.rename", "`name` required"))?;
    let s = e.session_mut();
    if s.tracks.iter().any(|x| x.name == name && x.id != t) {
        return Err(bad("track.rename", format!("a track named `{name}` already exists")));
    }
    let name: String = name.chars().take(64).collect();
    let bus = s.track(t).and_then(|track| match (track.kind, &track.mixer.input) {
        (TrackKind::Folder, Route::Bus(bus)) => Some(*bus),
        _ => None,
    });
    if let Some(track) = s.track_mut(t) {
        track.name.clone_from(&name);
    }
    if let Some(bus) = bus {
        let bus_name = unique_folder_bus_name(s, &name, Some(bus));
        if let Some(bus) = s.busses.iter_mut().find(|candidate| candidate.id == bus) {
            bus.name = bus_name;
        }
    }
    Ok(json!({"name": name}))
}

fn comments(e: &mut Engine, p: &Value) -> Result<Value> {
    let t = track_param(e, "track.comments", p, "track")?.ok_or_else(|| bad("track.comments", "`track` required"))?;
    let c = str_param(p, "comments").unwrap_or_default().to_string();
    if let Some(tr) = e.session_mut().track_mut(t) {
        tr.comments = c;
    }
    Ok(json!({}))
}

fn color(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.color", p)?;
    let c = match p.get("color") {
        Some(Value::Array(a)) if a.len() == 3 => {
            let v: Vec<u8> = a.iter().map(|x| x.as_u64().unwrap_or(0).min(255) as u8).collect();
            [v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0), v.get(2).copied().unwrap_or(0)]
        }
        Some(v) if v.is_u64() => openpt_model::TRACK_COLORS.get(v.as_u64().unwrap_or(0) as usize % 16).copied().unwrap_or([128, 128, 128]),
        _ => return Err(bad("track.color", "`color` must be [r,g,b] or a palette index")),
    };
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            tr.color = c;
        }
    }
    Ok(json!({"color": c}))
}

fn height(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.height", p)?;
    let h = match p.get("height").and_then(Value::as_f64) {
        Some(points) => TrackHeight::from_points(points as f32),
        None => str_param(p, "height").and_then(TrackHeight::from_id).ok_or_else(|| bad("track.height", "unknown height"))?,
    };
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            tr.height = h;
        }
    }
    Ok(json!({"height": h}))
}

fn height_step(e: &mut Engine, p: &Value, taller: bool) -> Result<Value> {
    let tracks = tracks_required(e, if taller { "track.height_up" } else { "track.height_down" }, p)?;
    let mut steps = Vec::new();
    for tr in tracks.iter().filter_map(|t| e.session().track(*t)) {
        let h = tr.height.step(taller);
        if h != tr.height {
            steps.push((tr.id, h));
        }
    }
    if !steps.is_empty() {
        let s = e.session_mut();
        for (t, h) in &steps {
            if let Some(tr) = s.track_mut(*t) {
                tr.height = *h;
            }
        }
    }
    Ok(json!({"changed": steps.len()}))
}

fn view(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.view", p)?;
    let v = str_param(p, "view").ok_or_else(|| bad("track.view", "`view` required"))?.to_string();
    let ok = matches!(v.as_str(), "waveform" | "warp" | "analysis" | "blocks" | "notes" | "regions" | "clip_gain" | "playlists")
        || openpt_model::AutoParam::parse(&v).is_some();
    if !ok {
        return Err(bad("track.view", format!("unknown view `{v}`")));
    }
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            tr.view = v.clone();
        }
    }
    Ok(json!({"view": v}))
}

fn move_track(e: &mut Engine, p: &Value) -> Result<Value> {
    let id = "track.move";
    if let Some(gap) = p.get("gap").and_then(Value::as_u64) {
        let mut moving = tracks_required(e, id, p)?;
        let s = e.session_mut();
        moving.sort_by_key(|t| s.track_index(*t));
        let gap = usize::try_from(gap).unwrap_or(usize::MAX).min(s.tracks.len());
        let before = moving.iter().filter(|t| s.track_index(**t).is_some_and(|i| i < gap)).count();
        let mut taken = Vec::new();
        for t in &moving {
            if let Some(i) = s.track_index(*t) {
                taken.push(s.tracks.remove(i));
            }
        }
        let at = gap.saturating_sub(before).min(s.tracks.len());
        for (k, tr) in taken.into_iter().enumerate() {
            s.tracks.insert(at + k, tr);
        }
        return Ok(json!({"at": at}));
    }
    let t = track_param(e, id, p, "track")?.ok_or_else(|| bad(id, "`track` required"))?;
    let to = i64_or(p, "to", 0).max(0) as usize;
    let s = e.session_mut();
    if let Some(i) = s.track_index(t) {
        let tr = s.tracks.remove(i);
        s.tracks.insert(to.min(s.tracks.len()), tr);
    }
    Ok(json!({}))
}

fn route_to_track(e: &mut Engine, p: &Value) -> Result<Value> {
    let id = "mix.route_to_track";
    let tracks = tracks_required(e, id, p)?;
    let dest = track_param(e, id, p, "dest")?.ok_or_else(|| bad(id, "`dest` required"))?;
    if tracks.contains(&dest) {
        return Err(bad(id, "a track cannot feed itself"));
    }
    let s = e.session_mut();
    let d = s.track(dest).ok_or_else(|| bad(id, "no such track"))?;
    let bus = match &d.mixer.input {
        Route::Bus(b) => *b,
        _ => {
            let (name, fmt) = (d.name.clone(), if d.format.channels() == 1 { ChannelFormat::Mono } else { d.format });
            let b = s.add_bus(&name, fmt);
            if let Some(d) = s.track_mut(dest) {
                d.mixer.input = Route::Bus(b);
            }
            b
        }
    };
    let slot = p.get("send_slot").and_then(Value::as_u64).map(|k| k as usize);
    let inf_default = s.edit.flag("pref.sends_default_inf");
    for t in &tracks {
        let Some(tr) = s.track_mut(*t) else { continue };
        match slot {
            Some(k) => {
                if let Some(x) = tr.mixer.sends.get_mut(k) {
                    *x = Some(match x.take() {
                        Some(old) => openpt_model::SendSlot { target: Route::Bus(bus), ..old },
                        None => {
                            let mut n = openpt_model::SendSlot::new(Route::Bus(bus));
                            n.level_db = if inf_default { -144.0 } else { 0.0 };
                            n
                        }
                    });
                }
            }
            None => tr.mixer.output = Route::Bus(bus),
        }
    }
    Ok(json!({"bus": bus.0}))
}

fn freeze(e: &mut Engine, p: &Value) -> Result<Value> {
    let mut tracks = tracks_required(e, "track.freeze", p)?;
    let s = e.session();
    let freeze = p.get("value").and_then(Value::as_bool).unwrap_or_else(|| !tracks.iter().all(|t| s.track(*t).is_some_and(Track::is_frozen)));
    if !freeze {
        for t in &tracks {
            crate::io::unfreeze_track(e, *t);
        }
        return Ok(json!({"frozen": false, "tracks": tracks}));
    }
    tracks.sort_by_key(|t| s.track(*t).is_some_and(|x| x.instrument.as_ref().is_some_and(|i| i.multi_out)));
    let mut out = Vec::new();
    for t in tracks {
        if crate::io::freeze_track(e, t)? {
            out.push(t);
        }
    }
    Ok(json!({"frozen": true, "tracks": out}))
}

fn commit(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.commit", p)?;
    let mut out = Vec::new();
    for t in tracks {
        if let Some(id) = crate::io::commit_track(e, t)? {
            out.push(id);
        }
    }
    Ok(json!({"tracks": out}))
}

fn bypass_inserts(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.bypass_inserts", p)?;
    let s = e.session_mut();
    let target = p
        .get("bypass")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| !tracks.iter().all(|t| s.track(*t).is_some_and(|tr| tr.mixer.inserts.iter().flatten().all(|i| i.bypass))));
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            for i in tr.mixer.inserts.iter_mut().flatten() {
                i.bypass = target;
            }
        }
    }
    Ok(json!({"bypass": target}))
}

fn mute_sends(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.mute_sends", p)?;
    let s = e.session_mut();
    let target = p.get("mute").and_then(Value::as_bool).unwrap_or(true);
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            for snd in tr.mixer.sends.iter_mut().flatten() {
                snd.mute = target;
            }
        }
    }
    Ok(json!({"mute": target}))
}

fn create_click(e: &mut Engine, _: &Value) -> Result<Value> {
    let s = e.session_mut();
    let id = s.add_track(TrackKind::Aux, ChannelFormat::Mono, Some("Click"));
    if let Some(t) = s.track_mut(id) {
        t.comments = "click".into();
    }
    s.edit.click = true;
    Ok(json!({"track": id}))
}

fn new_playlist(e: &mut Engine, p: &Value, dup: bool) -> Result<Value> {
    let tracks = tracks_required(e, "track.playlist_new", p)?;
    let name = str_param(p, "name").map(str::to_string);
    let s = e.session_mut();
    for t in &tracks {
        let mut clips = Vec::new();
        if dup && let Some(tr) = s.track(*t) {
            clips = tr.clips().to_vec();
        }
        for c in &mut clips {
            c.id = s.new_clip_id();
        }
        if let Some(tr) = s.track_mut(*t) {
            let n = name.clone().unwrap_or_else(|| format!("{}.{:02}", tr.name, tr.playlists.len() + 1));
            tr.playlists.push(Playlist { name: n, clips });
            tr.active_playlist = tr.playlists.len() - 1;
        }
    }
    Ok(json!({"tracks": tracks}))
}

fn select_playlist(e: &mut Engine, p: &Value) -> Result<Value> {
    let tracks = tracks_required(e, "track.playlist_select", p)?;
    let idx = p.get("index").and_then(Value::as_u64).map(|i| i as usize);
    let name = str_param(p, "name").map(str::to_string);
    let s = e.session_mut();
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            let i = idx.or_else(|| name.as_ref().and_then(|n| tr.playlists.iter().position(|p| &p.name == n)));
            match i {
                Some(i) if i < tr.playlists.len() => tr.active_playlist = i,
                _ => return Err(bad("track.playlist_select", "no such playlist")),
            }
        }
    }
    Ok(json!({}))
}

pub(crate) fn parse_route(s: &openpt_model::Session, v: &str) -> Route {
    match v.to_ascii_lowercase().as_str() {
        "" | "none" | "no input" | "no output" => Route::None,
        "main" | "out 1-2" | "master" => Route::Main,
        _ => s.bus_by_name(v).map_or_else(|| Route::Hardware(v.to_string()), |b| Route::Bus(b.id)),
    }
}

fn route(e: &mut Engine, p: &Value, input: bool) -> Result<Value> {
    let key = if input { "input" } else { "output" };
    let tracks = tracks_required(e, "track.route", p)?;
    let v = str_param(p, key).ok_or_else(|| bad("track.route", format!("`{key}` required")))?.to_string();
    let create_bus = bool_or(p, "create_bus", true);
    let s = e.session_mut();
    let mut r = parse_route(s, &v);
    let paths = if input { &s.inputs } else { &s.outputs };
    if let Route::Hardware(name) = &r
        && let Some(path) = paths.iter().find(|p| p.name.eq_ignore_ascii_case(name))
    {
        r = Route::Hardware(path.name.clone());
    } else if let Route::Hardware(name) = &r
        && create_bus
        && !name.to_ascii_lowercase().starts_with("in ")
    {
        let fmt = tracks
            .first()
            .and_then(|t| s.track(*t))
            .map_or(ChannelFormat::Stereo, |t| if t.kind == TrackKind::Aux { t.format } else { ChannelFormat::Stereo });
        r = Route::Bus(s.add_bus(&name.clone(), fmt));
    }
    if bool_or(p, "cascade", false) {
        return cascade(s, tracks, &r, input);
    }
    for t in &tracks {
        if let Some(tr) = s.track_mut(*t) {
            if input {
                tr.mixer.input = r.clone();
            } else {
                tr.mixer.output = r.clone();
            }
        }
    }
    Ok(json!({key: r}))
}

fn cascade(s: &mut openpt_model::Session, mut tracks: Vec<TrackId>, first: &Route, input: bool) -> Result<Value> {
    let id = if input { "track.input" } else { "track.output" };
    tracks.sort_by_key(|t| s.track_index(*t));
    let mut routes: Vec<Route> = Vec::new();
    match first {
        Route::Hardware(name) => {
            let paths: Vec<(String, usize, usize)> = (if input { &s.inputs } else { &s.outputs })
                .iter()
                .map(|p| (p.name.clone(), usize::from(p.first_channel), p.format.channels()))
                .collect();
            let (_, mut ch, width) = paths.iter().find(|p| p.0 == *name).cloned().ok_or_else(|| bad(id, "unknown path"))?;
            for t in &tracks {
                let w = if input { s.track(*t).map_or(1, |x| x.format.channels()) } else { width };
                let Some(p) = paths.iter().find(|p| p.1 == ch && p.2 == w) else { break };
                routes.push(Route::Hardware(p.0.clone()));
                ch += w;
            }
        }
        Route::Bus(b) => {
            let at = s.busses.iter().position(|x| x.id == *b).ok_or_else(|| bad(id, "unknown bus"))?;
            routes.extend(s.busses.iter().skip(at).take(tracks.len()).map(|x| Route::Bus(x.id)));
        }
        _ => return Err(bad(id, "cascading needs an interface path or a bus")),
    }
    let n = routes.len();
    for (t, r) in tracks.iter().zip(routes) {
        if let Some(tr) = s.track_mut(*t) {
            if input {
                tr.mixer.input = r;
            } else {
                tr.mixer.output = r;
            }
        }
    }
    Ok(json!({"assigned": n}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_tracks_move_together_and_route_to_an_existing_track() {
        let mut e = Engine::default();
        let ids: Vec<u64> =
            (0..5).map(|k| e.execute("track.new", &serde_json::json!({"name": format!("T{k}")})).unwrap()["tracks"][0].as_u64().unwrap()).collect();
        e.execute("track.move", &serde_json::json!({"tracks": [ids[3], ids[1]], "gap": 5})).unwrap();
        let names: Vec<String> = e.session().tracks.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names, ["T0", "T2", "T4", "T1", "T3"]);
        e.execute("track.move", &serde_json::json!({"tracks": [ids[1], ids[3]], "gap": 0})).unwrap();
        let names: Vec<String> = e.session().tracks.iter().map(|t| t.name.clone()).collect();
        assert_eq!(names, ["T1", "T3", "T0", "T2", "T4"]);
        let aux = e.execute("track.new", &serde_json::json!({"kind": "aux", "name": "Verb"})).unwrap()["tracks"][0].as_u64().unwrap();
        e.execute("mix.route_to_track", &serde_json::json!({"tracks": [ids[0], ids[2]], "dest": aux, "send_slot": 0})).unwrap();
        let s = e.session();
        let bus = match s.track(TrackId(aux)).unwrap().mixer.input {
            Route::Bus(b) => b,
            ref other => panic!("{other:?}"),
        };
        assert_eq!(s.bus(bus).unwrap().name, "Verb");
        for t in [ids[0], ids[2]] {
            assert_eq!(s.track(TrackId(t)).unwrap().mixer.sends[0].as_ref().unwrap().target, Route::Bus(bus));
        }
        e.execute("mix.route_to_track", &serde_json::json!({"tracks": [ids[4]], "dest": aux})).unwrap();
        assert_eq!(e.session().track(TrackId(ids[4])).unwrap().mixer.output, Route::Bus(bus));
        assert!(e.execute("mix.route_to_track", &serde_json::json!({"tracks": [aux], "dest": aux})).is_err());
    }

    #[test]
    fn inputs_and_busses_cascade_track_by_track() {
        let mut e = Engine::default();
        let mut ids = Vec::new();
        for f in ["mono", "mono", "stereo", "mono"] {
            ids.push(e.execute("track.new", &serde_json::json!({"format": f})).unwrap()["tracks"][0].as_u64().unwrap());
        }
        e.execute("track.input", &serde_json::json!({"tracks": ids, "input": "In 1", "cascade": true})).unwrap();
        let input = |e: &Engine, t: u64| e.session().track(TrackId(t)).map(|x| x.mixer.input.clone());
        let hw = |n: &str| Some(Route::Hardware(n.into()));
        assert_eq!([input(&e, ids[0]), input(&e, ids[1]), input(&e, ids[2]), input(&e, ids[3])], [hw("In 1"), hw("In 2"), hw("In 3-4"), hw("In 5")]);
        e.execute("setup.io", &serde_json::json!({"action": "create_busses", "name": "Bus", "count": 3})).unwrap();
        e.execute("track.output", &serde_json::json!({"tracks": [ids[0], ids[1]], "output": "Bus 2", "cascade": true})).unwrap();
        let out = |e: &Engine, t: u64| e.session().track(TrackId(t)).map(|x| x.mixer.output.clone());
        let bus = |e: &Engine, n: &str| Some(Route::Bus(e.session().bus_by_name(n).unwrap().id));
        assert_eq!(out(&e, ids[0]), bus(&e, "Bus 2"));
        assert_eq!(out(&e, ids[1]), bus(&e, "Bus 3"));
        assert!(e.execute("track.input", &serde_json::json!({"tracks": ids, "input": "none", "cascade": true})).is_err());
    }

    #[test]
    fn new_tracks_go_after_the_last_selected_track() {
        let mut e = crate::demo::demo_engine();
        let snare = e.session().track_by_name("Snare").unwrap().id;
        let kick = e.session().track_by_name("Kick").unwrap().id;
        e.execute("edit.select", &serde_json::json!({"tracks": [kick.0, snare.0]})).unwrap();
        let at = e.session().track_index(snare).unwrap();
        let r = e.execute("track.new", &serde_json::json!({"count": 2})).unwrap();
        let ids: Vec<u64> = r["tracks"].as_array().unwrap().iter().filter_map(|v| v.as_u64()).collect();
        let s = e.session();
        assert_eq!(s.track_index(TrackId(ids[0])), Some(at + 1));
        assert_eq!(s.track_index(TrackId(ids[1])), Some(at + 2));
    }

    #[test]
    fn split_into_mono_puts_the_tracks_under_the_source() {
        let mut e = crate::demo::demo_engine();
        let kick = e.session().track_by_name("Kick").unwrap().id;
        e.execute("edit.select", &serde_json::json!({"tracks": [kick.0]})).unwrap();
        let r = e.execute("track.new", &serde_json::json!({"format": "stereo", "name": "Gtr"})).unwrap();
        let st = TrackId(r["tracks"][0].as_u64().unwrap());
        let at = e.session().track_index(st).unwrap();
        let r = e.execute("track.split_into_mono", &serde_json::json!({"tracks": [st.0]})).unwrap();
        let ids: Vec<u64> = r["tracks"].as_array().unwrap().iter().filter_map(|v| v.as_u64()).collect();
        let s = e.session();
        assert_eq!(s.track_index(TrackId(ids[0])), Some(at + 1));
        assert_eq!(s.track_index(TrackId(ids[1])), Some(at + 2));
        assert_eq!(s.track(TrackId(ids[1])).unwrap().name, "Gtr.R");
    }

    #[test]
    fn split_into_mono_gives_each_track_its_own_channel() {
        let mut e = Engine::default();
        let r = e.execute("track.new", &json!({"format": "stereo", "name": "Gtr"})).unwrap();
        let st = TrackId(r["tracks"][0].as_u64().unwrap());
        let s = e.session_mut();
        let src = crate::io::add_source(
            s,
            "gtr.wav",
            openpt_audio_io::AudioBuffer { sample_rate: s.sample_rate.hz(), channels: vec![vec![0.25; 100], vec![-0.5; 100]] },
            None,
            openpt_audio_io::FileFormat::Wav,
        );
        let clip = openpt_model::Clip::audio(s.new_clip_id(), "gtr", src, 0, 0, 100);
        s.track_mut(st).unwrap().playlist_mut().unwrap().clips.push(clip);
        let r = e.execute("track.split_into_mono", &json!({"tracks": [st.0]})).unwrap();
        let ids: Vec<TrackId> = r["tracks"].as_array().unwrap().iter().filter_map(|v| v.as_u64()).map(TrackId).collect();
        let level = |t: TrackId| openpt_mix::render_clips(e.session(), t, openpt_time::Range::new(0, 50))[0][10];
        assert_eq!(level(ids[0]), 0.25);
        assert_eq!(level(ids[1]), -0.5);
    }

    #[test]
    fn comp_from_alternate_playlist() {
        let mut e = crate::demo::demo_engine();
        let kick = e.session().track_by_name("Kick").map(|t| t.id.0).unwrap();
        e.execute("track.playlist_duplicate", &json!({"track": kick})).unwrap();
        e.execute("edit.clear", &json!({"tracks": [kick], "start": {"seconds": 10.0}, "end": {"seconds": 12.0}})).unwrap();
        let gap = |e: &Engine| {
            e.session().track(openpt_model::TrackId(kick)).unwrap().playlist().unwrap().clip_at(e.session().sample_rate.samples(11.0)).is_none()
        };
        assert!(gap(&e));
        e.execute("track.playlist_promote", &json!({"track": kick, "playlist": 0, "start": {"seconds": 10.0}, "end": {"seconds": 12.0}})).unwrap();
        assert!(!gap(&e));
        assert!(e.execute("track.playlist_promote", &json!({"track": kick, "playlist": 1, "start": 0, "end": 10})).is_err());
    }

    #[test]
    fn folder_routes_members_through_its_bus() {
        let mut e = crate::demo::demo_engine();
        let r = e.execute("track.move_to_new_folder", &json!({"tracks": ["Kick", "Snare"], "name": "Drums"})).unwrap();
        assert!(r["bus"].is_u64());
        let s = e.session();
        let kick = s.track_by_name("Kick").unwrap();
        let snare = s.track_by_name("Snare").unwrap();
        let folder = s.tracks.iter().find(|track| track.kind == TrackKind::Folder).unwrap();
        assert!(matches!(kick.mixer.output, Route::Bus(_)));
        assert_eq!(folder.mixer.input, kick.mixer.output);
        assert_eq!(folder.mixer.input, snare.mixer.output);
        assert_eq!(s.track_index(folder.id).unwrap() + 1, s.track_index(kick.id).unwrap());
        assert_eq!(s.track_index(kick.id).unwrap() + 1, s.track_index(snare.id).unwrap());
    }

    #[test]
    fn a_basic_folder_or_an_unrouted_one_leaves_outputs_alone() {
        let mut e = crate::demo::demo_engine();
        let r = e.execute("track.move_to_new_folder", &json!({"tracks": ["Kick"], "name": "Drums", "routing": false})).unwrap();
        assert!(r["bus"].is_null());
        let s = e.session();
        assert_eq!(s.track_by_name("Kick").unwrap().mixer.output, Route::Main);
        assert_eq!(s.track_by_name("Drums").unwrap().mixer.input, Route::None);
        let r = e.execute("track.move_to_new_folder", &json!({"tracks": ["Snare"], "name": "Snares", "route": false})).unwrap();
        let s = e.session();
        assert!(r["bus"].is_u64());
        assert_eq!(s.track_by_name("Snare").unwrap().mixer.output, Route::Main);
        assert!(s.busses.iter().any(|b| b.name == "Snares"));
    }

    #[test]
    fn empty_folder_owns_a_unique_bus_and_renames_it() {
        let mut e = crate::demo::demo_engine();
        let first = e.execute("track.new", &json!({"kind": "folder", "name": "Guitars"})).unwrap();
        let second = e.execute("track.new", &json!({"kind": "folder", "name": "Vocals"})).unwrap();
        let first = TrackId(first["tracks"][0].as_u64().unwrap());
        let second = TrackId(second["tracks"][0].as_u64().unwrap());
        let first_bus = match e.session().track(first).unwrap().mixer.input {
            Route::Bus(bus) => bus,
            _ => panic!("folder did not receive a bus"),
        };
        let second_bus = match e.session().track(second).unwrap().mixer.input {
            Route::Bus(bus) => bus,
            _ => panic!("folder did not receive a bus"),
        };
        assert_ne!(first_bus, second_bus);
        e.session_mut().add_bus("Percussion", ChannelFormat::Stereo);
        e.execute("track.rename", &json!({"track": first.0, "name": "Percussion"})).unwrap();
        let renamed = e.session().busses.iter().find(|bus| bus.id == first_bus).unwrap();
        assert_eq!(renamed.name, "Percussion 2");
    }

    #[test]
    fn tracks_can_move_between_nested_folders_and_leave() {
        let mut e = crate::demo::demo_engine();
        let outer = e.execute("track.new", &json!({"kind": "folder", "name": "Band"})).unwrap();
        let inner = e.execute("track.new", &json!({"kind": "folder", "name": "Drums"})).unwrap();
        let outer = TrackId(outer["tracks"][0].as_u64().unwrap());
        let inner = TrackId(inner["tracks"][0].as_u64().unwrap());

        e.execute("track.move_to_folder", &json!({"tracks": ["Kick"], "folder": inner.0})).unwrap();
        e.execute("track.move_to_folder", &json!({"tracks": [inner.0], "folder": outer.0})).unwrap();
        assert!(e.execute("track.move_to_folder", &json!({"tracks": [outer.0], "folder": inner.0})).is_err());

        let kick = e.session().track_by_name("Kick").unwrap();
        assert_eq!(kick.folder, Some(inner));
        assert_eq!(kick.mixer.output, e.session().track(inner).unwrap().mixer.input);
        assert_eq!(e.session().track_index(outer).unwrap() + 1, e.session().track_index(inner).unwrap());
        assert_eq!(e.session().track_index(inner).unwrap() + 1, e.session().track_index(kick.id).unwrap());

        e.execute("track.remove_from_folder", &json!({"tracks": ["Kick"]})).unwrap();
        let kick = e.session().track_by_name("Kick").unwrap();
        assert_eq!(kick.folder, Some(outer));
        assert_eq!(kick.mixer.output, e.session().track(outer).unwrap().mixer.input);

        e.execute("track.move_to_folder", &json!({"tracks": ["Kick"], "folder": inner.0})).unwrap();
        e.execute("track.remove_from_folder", &json!({"tracks": [inner.0]})).unwrap();
        let inner_track = e.session().track(inner).unwrap();
        let kick = e.session().track_by_name("Kick").unwrap();
        assert_eq!(inner_track.folder, None);
        assert_eq!(inner_track.mixer.output, Route::Main);
        assert_eq!(kick.folder, Some(inner));
        assert_eq!(e.session().track_index(inner).unwrap() + 1, e.session().track_index(kick.id).unwrap());

        e.execute("track.delete", &json!({"tracks": [inner.0]})).unwrap();
        let kick = e.session().track_by_name("Kick").unwrap();
        assert_eq!(kick.folder, None);
        assert_eq!(kick.mixer.output, Route::Main);
    }

    #[test]
    fn heights_take_points_and_step_through_the_presets() {
        let mut e = crate::demo::demo_engine();
        let height = |e: &Engine, name: &str| e.session().track_by_name(name).map(|t| t.height);
        e.execute("track.height", &json!({"tracks": ["Kick"], "height": 57})).unwrap();
        assert_eq!(height(&e, "Kick"), Some(TrackHeight::Custom(57)));
        e.execute("track.height_up", &json!({"tracks": ["Kick", "Snare"]})).unwrap();
        assert_eq!((height(&e, "Kick"), height(&e, "Snare")), (Some(TrackHeight::Medium), Some(TrackHeight::Large)));
        e.execute("track.height", &json!({"tracks": ["Kick"], "height": "extreme"})).unwrap();
        let steps = e.undo_history().len();
        assert_eq!(e.execute("track.height_up", &json!({"tracks": ["Kick"]})).unwrap()["changed"], 0);
        assert_eq!(e.undo_history().len(), steps);
        e.execute("track.height_down", &json!({"tracks": ["Kick"]})).unwrap();
        assert_eq!(height(&e, "Kick"), Some(TrackHeight::Jumbo));
    }

    #[test]
    fn vca_null_clears_the_assignment() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({"name": "Member"})).unwrap();
        e.execute("track.new", &json!({"kind": "vca", "name": "Master"})).unwrap();
        let (member, master) = (e.session().tracks[0].id, e.session().tracks[1].id);
        let vca = |e: &Engine| e.session().track(member).unwrap().mixer.vca;
        e.execute("track.vca", &json!({"tracks": [member.0], "vca": master.0})).unwrap();
        assert_eq!(vca(&e), Some(master.0));
        for invalid in [json!(true), json!(999), json!("Missing"), json!(member.0)] {
            assert!(e.execute("track.vca", &json!({"tracks": [member.0], "vca": invalid})).is_err());
            assert_eq!(vca(&e), Some(master.0));
        }
        e.execute("track.vca", &json!({"tracks": [member.0], "vca": null})).unwrap();
        assert_eq!(vca(&e), None);
        assert!(e.undo());
        assert_eq!(vca(&e), Some(master.0));
    }

    #[test]
    fn a_vca_takes_a_mix_group_and_never_loops() {
        let mut e = Engine::default();
        for (kind, name) in [("audio", "Kick"), ("audio", "Snare"), ("audio", "Bass"), ("vca", "Drums"), ("vca", "All")] {
            e.execute("track.new", &json!({"kind": kind, "name": name})).unwrap();
        }
        let id = |e: &Engine, n: &str| e.session().tracks.iter().find(|t| t.name == n).unwrap().id;
        let masters = |e: &Engine, n: &str| -> Vec<String> {
            let s = e.session();
            s.vca_masters(s.tracks.iter().find(|t| t.name == n).unwrap()).iter().map(|v| v.name.clone()).collect()
        };
        let (drums, all) = (id(&e, "Drums"), id(&e, "All"));
        e.execute("track.group", &json!({"tracks": ["Kick", "Snare"], "name": "Kit"})).unwrap();
        e.execute("track.vca_group", &json!({"vca": drums.0, "group": "Kit"})).unwrap();
        assert_eq!((masters(&e, "Kick"), masters(&e, "Snare"), masters(&e, "Bass")), (vec!["Drums".into()], vec!["Drums".into()], vec![]));
        assert!(e.execute("track.vca", &json!({"tracks": [id(&e, "Bass").0], "vca": drums.0})).is_err());
        e.execute("track.vca", &json!({"tracks": [drums.0], "vca": all.0})).unwrap();
        assert_eq!(masters(&e, "Kick"), vec!["Drums".to_string(), "All".into()]);
        assert!(e.execute("track.vca", &json!({"tracks": [all.0], "vca": drums.0})).is_err());
        assert!(e.execute("track.vca", &json!({"tracks": [all.0], "vca": all.0})).is_err());
        e.execute("track.vca_group", &json!({"vca": drums.0, "group": null})).unwrap();
        assert_eq!((masters(&e, "Kick"), masters(&e, "Drums")), (vec![], vec!["All".to_string()]));
    }

    #[test]
    fn a_vca_follows_its_group_live() {
        let mut e = Engine::default();
        for (kind, name) in [("audio", "Back"), ("audio", "Lead"), ("audio", "Bass"), ("vca", "VB"), ("vca", "VL"), ("vca", "Vox")] {
            e.execute("track.new", &json!({"kind": kind, "name": name})).unwrap();
        }
        let id = |e: &Engine, n: &str| e.session().tracks.iter().find(|t| t.name == n).unwrap().id;
        let masters = |e: &Engine, n: &str| -> Vec<String> {
            let s = e.session();
            s.vca_masters(s.tracks.iter().find(|t| t.name == n).unwrap()).iter().map(|v| v.name.clone()).collect()
        };
        e.execute("track.group", &json!({"tracks": ["Back"], "name": "Back V"})).unwrap();
        e.execute("track.group", &json!({"tracks": ["Lead"], "name": "Lead V"})).unwrap();
        e.execute("track.group", &json!({"tracks": ["Back", "Lead"], "name": "Vocals"})).unwrap();
        for (v, g) in [("VB", "Back V"), ("VL", "Lead V"), ("Vox", "Vocals")] {
            e.execute("track.vca_group", &json!({"vca": id(&e, v).0, "group": g})).unwrap();
        }
        assert_eq!(masters(&e, "Back"), vec!["VB".to_string(), "Vox".into()]);
        assert_eq!(masters(&e, "Lead"), vec!["VL".to_string(), "Vox".into()]);
        let bass = id(&e, "Bass");
        e.execute("track.group_modify", &json!({"group": "Vocals", "add": [bass.0]})).unwrap();
        assert_eq!(masters(&e, "Bass"), vec!["Vox".to_string()]);
        e.execute("track.group_modify", &json!({"group": "Vocals", "remove": [bass.0]})).unwrap();
        assert!(masters(&e, "Bass").is_empty());
        e.execute("track.ungroup", &json!({"group": "Vocals"})).unwrap();
        assert_eq!(e.session().track(id(&e, "Vox")).unwrap().mixer.vca_group, None);
        assert_eq!(masters(&e, "Back"), vec!["VB".to_string()]);
        let vl = id(&e, "VL");
        e.execute("track.vca", &json!({"tracks": [bass.0], "vca": id(&e, "Vox").0})).unwrap();
        e.execute("track.delete", &json!({"tracks": [id(&e, "Vox").0, vl.0]})).unwrap();
        assert!(e.session().tracks.iter().all(|t| t.mixer.vca.is_none()));
        assert!(masters(&e, "Lead").is_empty());
    }

    #[test]
    fn widening_a_folder_widens_its_bus() {
        let mut e = Engine::default();
        e.execute("track.new", &json!({"kind": "folder", "format": "mono", "name": "Drums"})).unwrap();
        let f = e.session().tracks[0].id;
        let bus_fmt = |e: &Engine| match &e.session().track(f).unwrap().mixer.input {
            Route::Bus(b) => e.session().bus(*b).unwrap().format,
            r => panic!("{r:?}"),
        };
        assert_eq!(bus_fmt(&e), ChannelFormat::Mono);
        e.execute("track.change_width", &json!({"tracks": [f.0], "format": "stereo"})).unwrap();
        assert_eq!((e.session().track(f).unwrap().format, bus_fmt(&e)), (ChannelFormat::Stereo, ChannelFormat::Stereo));
    }

    #[test]
    fn opening_an_older_session_binds_each_vca_to_its_group() {
        let mut e = Engine::default();
        for (kind, name) in [("audio", "Kick"), ("audio", "Snare"), ("vca", "Drums")] {
            e.execute("track.new", &json!({"kind": kind, "name": name})).unwrap();
        }
        e.execute("track.group", &json!({"tracks": ["Kick", "Snare"], "name": "Kit"})).unwrap();
        let mut s = e.session().clone();
        let v = s.tracks[2].id.0;
        s.tracks[0].mixer.vca = Some(v);
        s.tracks[1].mixer.vca = Some(v);
        e.replace_session(s);
        let s = e.session();
        assert_eq!(s.tracks[2].mixer.vca_group, Some(s.groups[0].id));
        assert!(s.tracks.iter().all(|t| t.mixer.vca.is_none()));
        assert_eq!(s.vca_members(s.tracks[2].id), vec![s.tracks[0].id, s.tracks[1].id]);
    }

    #[test]
    fn a_vca_grouped_with_its_tracks_takes_that_group() {
        let mut e = Engine::default();
        for (kind, name) in [("audio", "Back"), ("audio", "Lead"), ("vca", "VB"), ("vca", "Vox"), ("vca", "All")] {
            e.execute("track.new", &json!({"kind": kind, "name": name})).unwrap();
        }
        e.execute("track.group", &json!({"tracks": ["Back", "VB"], "name": "Back V"})).unwrap();
        e.execute("track.group", &json!({"tracks": ["Back", "Lead", "Vox"], "name": "Vocals"})).unwrap();
        e.execute("track.group", &json!({"tracks": ["Vox"], "name": "Top"})).unwrap();
        let mut s = e.session().clone();
        let top = s.groups[2].id;
        s.tracks[4].mixer.vca_group = Some(top);
        e.replace_session(s);
        let s = e.session();
        let by = |n: &str| s.tracks.iter().find(|t| t.name == n).unwrap();
        let g = |n: &str| s.groups.iter().find(|g| g.name == n).unwrap();
        assert_eq!(by("VB").mixer.vca_group, Some(g("Back V").id));
        assert_eq!(by("Vox").mixer.vca_group, Some(g("Vocals").id));
        assert!(!g("Back V").members.contains(&by("VB").id) && !g("Vocals").members.contains(&by("Vox").id));
        assert!(g("Top").members.contains(&by("Vox").id));
        let names: Vec<&str> = s.vca_masters(by("Back")).iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["VB", "Vox", "All"]);
    }
}
