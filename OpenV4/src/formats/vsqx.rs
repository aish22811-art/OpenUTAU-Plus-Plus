//! Minimal VSQX4 XML reader for the editor-produced score.
//!
//! The editor/frontend (VOCALOID4) resolves lyrics to phoneme rows and stores
//! them in `<note><p>...</p></note>`; we keep those rows verbatim.  Note tick
//! positions are relative to their `<vsPart><t>` start, while tempo map ticks
//! are absolute song ticks.  Tempo `<v>` is centi-BPM (12800 = 128.00 BPM).

/// A point of `<nStyle><seq id="vibDep|vibRate">` (V4 `<cc><p>/<v>`) or the
/// V3-style `<seqAttr><elem><posNrm>/<elv>` representation.
#[derive(Debug, Clone, Copy)]
pub struct VsqxSeqPoint {
    pub pos: i64,
    pub elv: i64,
}

#[derive(Debug, Clone)]
pub struct VsqxSeq {
    pub id: String,
    pub points: Vec<VsqxSeqPoint>,
}

#[derive(Debug, Clone)]
pub struct VsqxNote {
    /// Absolute song tick of the note start (part start + note offset).
    pub tick: u32,
    pub dur_ticks: u32,
    pub midi: u8,
    pub velocity: u8,
    pub lyric: String,
    /// Phoneme rows from `<p>` split on whitespace, kept as editor wrote them.
    pub rows: Vec<String>,
    /// `<nStyle>` values keyed by `id` (e.g. `vibLen`, `vibType`).
    pub style: Vec<(String, String)>,
    /// `<nStyle><seq>` / `<seqAttr>` breakpoint sequences (vibDep/vibRate).
    pub seqs: Vec<VsqxSeq>,
    /// `<pStyle>` of the part containing this note (fallback for nStyle ids).
    pub part_style: Vec<(String, String)>,
}

/// One `<cc>` control-change point (part-level curve).
#[derive(Debug, Clone)]
pub struct VsqxCc {
    /// Absolute song tick (part `<t>` + point `<t>`).
    pub tick: u32,
    /// Single-letter VSQX id: D=dynamics, B=breathiness, R=brightness,
    /// C=clearness, G=gender, P=pitch bend, S=PBS, T=portamento, ...
    pub id: String,
    pub value: i64,
}

#[derive(Debug, Clone)]
pub struct VsqxTrack {
    pub name: String,
    pub t_no: i64,
    /// `<mixer><vsUnit><iGin>` input gain (dB) for this track.
    pub input_gain: i64,
    pub notes: Vec<VsqxNote>,
    /// `<pStyle>` defaults for the part (same ids as `<nStyle>`).
    pub style: Vec<(String, String)>,
    /// `<cc>` control-change curves for the part.
    pub control_changes: Vec<VsqxCc>,
}

#[derive(Debug, Clone)]
pub struct VsqxFile {
    pub resolution: u32,
    pub pre_measure: u32,
    /// (tick, centi-BPM), sorted by tick.
    pub tempos: Vec<(u32, u32)>,
    pub tracks: Vec<VsqxTrack>,
}

impl VsqxFile {
    /// Convert an absolute song tick to seconds using the tempo map.
    pub fn tick_to_sec(&self, tick: f64) -> f64 {
        let res = self.resolution.max(1) as f64;
        let mut cur_tick = 0.0f64;
        let mut cur_bpm = self
            .tempos
            .first()
            .map(|&(_, v)| f64::from(v))
            .unwrap_or(12000.0)
            / 100.0;
        let mut sec = 0.0f64;
        for &(tt, v) in &self.tempos {
            let tt_f = f64::from(tt);
            if tt_f > tick {
                break;
            }
            if tt_f > cur_tick {
                sec += (tt_f - cur_tick) / res * 60.0 / cur_bpm.max(1e-9);
                cur_tick = tt_f;
            }
            cur_bpm = f64::from(v) / 100.0;
        }
        if tick > cur_tick {
            sec += (tick - cur_tick) / res * 60.0 / cur_bpm.max(1e-9);
        }
        sec
    }
}

#[derive(Debug, Clone)]
struct XmlNode {
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn attr(&self, key: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }
    fn child(&self, name: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.name == name)
    }
    fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.name == name)
    }
    fn child_text(&self, name: &str) -> Option<&str> {
        self.child(name).map(|c| c.text.trim())
    }
}

fn parse_attrs(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        let ks = i;
        while i < b.len() && b[i] != b'=' && !(b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() || b[i] != b'=' {
            break;
        }
        let key = s[ks..i].trim().to_string();
        i += 1;
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        let q = b[i];
        if q == b'"' || q == b'\'' {
            i += 1;
            let vs = i;
            while i < b.len() && b[i] != q {
                i += 1;
            }
            let val = s[vs..i].to_string();
            if i < b.len() {
                i += 1;
            }
            out.push((key, val));
        } else {
            let vs = i;
            while i < b.len() && !(b[i] as char).is_whitespace() {
                i += 1;
            }
            out.push((key, s[vs..i].to_string()));
        }
    }
    out
}

/// Parse a simple XML document into a lightweight DOM.  Handles comments,
/// CDATA and self-closing tags; sufficient for VSQX control files.
fn parse_xml(data: &str) -> Option<XmlNode> {
    let mut root: Option<XmlNode> = None;
    let mut stack: Vec<XmlNode> = Vec::new();
    let bytes = data.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if data[i..].starts_with("<!--") {
                if let Some(e) = data[i + 4..].find("-->") {
                    i += 4 + e + 3;
                    continue;
                }
                break;
            }
            if data[i..].starts_with("<![CDATA[") {
                if let Some(e) = data[i + 9..].find("]]>") {
                    let txt = &data[i + 9..i + 9 + e];
                    if let Some(cur) = stack.last_mut() {
                        cur.text.push_str(txt);
                    }
                    i += 9 + e + 3;
                    continue;
                }
                break;
            }
            if data[i..].starts_with("<?") {
                if let Some(e) = data[i + 2..].find("?>") {
                    i += 2 + e + 2;
                    continue;
                }
                break;
            }
            let end = data[i + 1..].find('>')? + i + 1;
            let inner = &data[i + 1..end];
            if let Some(rest) = inner.strip_prefix('/') {
                let name = rest.trim();
                if let Some(node) = stack.pop() {
                    debug_assert_eq!(node.name, name);
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        root = Some(node);
                    }
                }
            } else {
                let self_close = inner.ends_with('/');
                let body = if self_close {
                    &inner[..inner.len() - 1]
                } else {
                    inner
                };
                let mut sp = body.splitn(2, |c: char| c.is_whitespace());
                let name = sp.next().unwrap_or("").trim().to_string();
                let attrs = parse_attrs(sp.next().unwrap_or(""));
                let node = XmlNode {
                    name,
                    attrs,
                    text: String::new(),
                    children: Vec::new(),
                };
                if self_close {
                    if let Some(parent) = stack.last_mut() {
                        parent.children.push(node);
                    } else {
                        root = Some(node);
                    }
                } else {
                    stack.push(node);
                }
            }
            i = end + 1;
        } else {
            let next = data[i..].find('<').map(|x| i + x).unwrap_or(bytes.len());
            let txt = &data[i..next];
            if let Some(cur) = stack.last_mut() {
                cur.text.push_str(txt);
            }
            i = next;
        }
    }
    // Unwind truncated documents gracefully.
    while let Some(node) = stack.pop() {
        if let Some(parent) = stack.last_mut() {
            parent.children.push(node);
        } else {
            root = Some(node);
        }
    }
    root
}

pub fn parse_vsqx(data: &[u8]) -> Result<VsqxFile, String> {
    let text = std::str::from_utf8(data).map_err(|e| e.to_string())?;
    let root = parse_xml(text).ok_or("invalid VSQX XML")?;
    let mt = root.child("masterTrack").ok_or("missing masterTrack")?;
    let resolution = mt
        .child_text("resolution")
        .and_then(|s| s.parse().ok())
        .unwrap_or(480);
    let pre_measure = mt
        .child_text("preMeasure")
        .and_then(|s| s.parse().ok())
        .unwrap_or(4);
    let mut tempos = Vec::new();
    for t in mt.children_named("tempo") {
        let tick = t.child_text("t").and_then(|s| s.parse().ok()).unwrap_or(0);
        let v = t
            .child_text("v")
            .and_then(|s| s.parse().ok())
            .unwrap_or(12000);
        tempos.push((tick, v));
    }
    tempos.sort_by_key(|x| x.0);
    let mut mixer_gin: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    if let Some(mx) = root.child("mixer") {
        for u in mx.children_named("vsUnit") {
            let tno = u
                .child_text("tNo")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(-1);
            let gin = u
                .child_text("iGin")
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(0);
            mixer_gin.insert(tno, gin);
        }
    }
    let mut tracks = Vec::new();
    for vs in root.children_named("vsTrack") {
        let name = vs.child_text("name").unwrap_or("").to_string();
        let t_no = vs
            .child_text("tNo")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(-1);
        let input_gain = mixer_gin.get(&t_no).copied().unwrap_or(0);
        let mut notes = Vec::new();
        let mut part_style: Vec<(String, String)> = Vec::new();
        let mut control_changes: Vec<VsqxCc> = Vec::new();
        for part in vs.children_named("vsPart") {
            let part_tick = part
                .child_text("t")
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(0);
            let mut cur_part_style: Vec<(String, String)> = Vec::new();
            if let Some(ps) = part.child("pStyle") {
                for v in ps.children_named("v") {
                    if let Some(id) = v.attr("id") {
                        let pair = (id.to_string(), v.text.trim().to_string());
                        cur_part_style.push(pair.clone());
                        if !part_style.iter().any(|(k, _)| k == &pair.0) {
                            part_style.push(pair);
                        }
                    }
                }
            }
            for cc in part.children_named("cc") {
                let tick = cc
                    .child_text("t")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                if let Some(v) = cc.child("v") {
                    if let Some(id) = v.attr("id") {
                        let value = v.text.trim().parse::<i64>().unwrap_or(64);
                        control_changes.push(VsqxCc {
                            tick: part_tick + tick,
                            id: id.to_string(),
                            value,
                        });
                    }
                }
            }
            for n in part.children_named("note") {
                let rel_tick = n
                    .child_text("t")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let dur = n
                    .child_text("dur")
                    .and_then(|s| s.parse::<u32>().ok())
                    .unwrap_or(0);
                let midi = n
                    .child_text("n")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(60);
                let velocity = n
                    .child_text("v")
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(64);
                let lyric = n.child_text("y").unwrap_or("").to_string();
                let rows: Vec<String> = n
                    .child_text("p")
                    .unwrap_or("")
                    .split_whitespace()
                    .map(|s| s.to_string())
                    .collect();
                let mut style = Vec::new();
                let mut seqs = Vec::new();
                if let Some(ns) = n.child("nStyle") {
                    for v in ns.children_named("v") {
                        if let Some(id) = v.attr("id") {
                            style.push((id.to_string(), v.text.trim().to_string()));
                        }
                    }
                    for sq in ns.children_named("seq") {
                        let Some(id) = sq.attr("id") else { continue };
                        let mut points = Vec::new();
                        for cc in sq.children_named("cc") {
                            let pos = cc
                                .child_text("p")
                                .and_then(|s| s.parse::<i64>().ok())
                                .unwrap_or(0);
                            let elv = cc
                                .child_text("v")
                                .and_then(|s| s.parse::<i64>().ok())
                                .unwrap_or(0);
                            points.push(VsqxSeqPoint { pos, elv });
                        }
                        if !points.is_empty() {
                            seqs.push(VsqxSeq {
                                id: id.to_string(),
                                points,
                            });
                        }
                    }
                    // V3-style sequential attributes, if present in a VSQX4
                    // container: <seqAttr id="vibDep"><elem><posNrm>..</posNrm><elv>..</elv></elem>.
                    for sa in ns.children_named("seqAttr") {
                        let Some(id) = sa.attr("id") else { continue };
                        let mut points = Vec::new();
                        for el in sa.children_named("elem") {
                            let pos = el
                                .child_text("posNrm")
                                .and_then(|s| s.parse::<i64>().ok())
                                .unwrap_or(0);
                            let elv = el
                                .child_text("elv")
                                .and_then(|s| s.parse::<i64>().ok())
                                .unwrap_or(0);
                            points.push(VsqxSeqPoint { pos, elv });
                        }
                        if !points.is_empty() {
                            seqs.push(VsqxSeq {
                                id: id.to_string(),
                                points,
                            });
                        }
                    }
                }
                notes.push(VsqxNote {
                    tick: part_tick + rel_tick,
                    dur_ticks: dur,
                    midi,
                    velocity,
                    lyric,
                    rows,
                    style,
                    seqs,
                    part_style: cur_part_style.clone(),
                });
            }
        }
        notes.sort_by_key(|n| n.tick);
        // VOCALOID tie/extension notes carry `-` in `<p>`: inherit the last
        // phoneme of the preceding note (e.g. melisma on a vowel or coda).
        {
            let mut prev_last: Option<String> = None;
            for n in notes.iter_mut() {
                if n.rows.iter().any(|r| r == "-") {
                    let mut out: Vec<String> = Vec::with_capacity(n.rows.len());
                    for r in n.rows.iter() {
                        if r == "-" {
                            if let Some(p) = &prev_last {
                                out.push(p.clone());
                            }
                        } else {
                            out.push(r.clone());
                        }
                    }
                    n.rows = out;
                }
                if let Some(last) = n.rows.last() {
                    prev_last = Some(last.clone());
                }
            }
        }
        control_changes.sort_by_key(|c| c.tick);
        tracks.push(VsqxTrack {
            name,
            t_no,
            input_gain,
            notes,
            style: part_style,
            control_changes,
        });
    }
    Ok(VsqxFile {
        resolution,
        pre_measure,
        tempos,
        tracks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<vsq4 xmlns="http://www.yamaha.co.jp/vocaloid/schema/vsq4/">
  <masterTrack><resolution>480</resolution><preMeasure>4</preMeasure>
    <tempo><t>0</t><v>12000</v></tempo></masterTrack>
  <vsTrack><name>Track</name><vsPart><t>5760</t>
    <pStyle><v id="accent">50</v><v id="opening">127</v></pStyle>
    <cc><t>0</t><v id="D">64</v></cc>
    <cc><t>480</t><v id="D">127</v></cc>
    <cc><t>960</t><v id="C">15</v></cc>
    <note><t>480</t><dur>960</dur><n>60</n><v>64</v><y>la</y><p>l a</p>
      <nStyle><v id="accent">70</v><v id="decay">40</v><v id="opening">64</v></nStyle>
    </note>
  </vsPart></vsTrack>
</vsq4>"#;

    #[test]
    fn parses_pstyle_nstyle_and_cc() {
        let f = parse_vsqx(SAMPLE.as_bytes()).unwrap();
        assert_eq!(f.resolution, 480);
        assert_eq!(f.tracks.len(), 1);
        let tr = &f.tracks[0];
        assert_eq!(tr.style.len(), 2);
        assert_eq!(tr.style[0], ("accent".to_string(), "50".to_string()));
        assert_eq!(tr.control_changes.len(), 3);
        assert_eq!(tr.control_changes[0].tick, 5760);
        assert_eq!(tr.control_changes[0].id, "D");
        assert_eq!(tr.control_changes[0].value, 64);
        assert_eq!(tr.control_changes[1].tick, 6240);
        assert_eq!(tr.control_changes[1].value, 127);
        assert_eq!(tr.control_changes[2].id, "C");
        assert_eq!(tr.control_changes[2].value, 15);
        assert_eq!(tr.notes.len(), 1);
        let n = &tr.notes[0];
        assert_eq!(n.tick, 6240);
        assert_eq!(n.dur_ticks, 960);
        assert_eq!(n.rows, vec!["l".to_string(), "a".to_string()]);
        assert!(n.style.contains(&("accent".to_string(), "70".to_string())));
        assert!(n.style.contains(&("decay".to_string(), "40".to_string())));
        assert!(n.style.contains(&("opening".to_string(), "64".to_string())));
        assert!(
            n.part_style
                .contains(&("accent".to_string(), "50".to_string()))
        );
        assert!(n.seqs.is_empty());
        assert!(
            n.part_style
                .contains(&("opening".to_string(), "127".to_string()))
        );
    }
    #[test]
    fn parses_nstyle_seq_and_seqattr() {
        let doc = r#"<vsq4><masterTrack><resolution>480</resolution><preMeasure>4</preMeasure>
<tempo><t>0</t><v>12000</v></tempo></masterTrack>
<vsTrack><name>T</name><vsPart><t>0</t>
<note><t>960</t><dur>3840</dur><n>69</n><v>64</v><y>i:</y><p>i:</p>
<nStyle><v id="vibLen">100</v><v id="vibType">1</v>
<seq id="vibDep"><cc><p>0</p><v>64</v></cc><cc><p>65535</p><v>64</v></cc></seq>
<seq id="vibRate"><cc><p>0</p><v>50</v></cc></seq>
<seqAttr id="vibDep"><elem><posNrm>1234</posNrm><elv>7</elv></elem></seqAttr>
</nStyle></note></vsPart></vsTrack></vsq4>"#;
        let f = parse_vsqx(doc.as_bytes()).unwrap();
        let n = &f.tracks[0].notes[0];
        assert_eq!(n.seqs.len(), 3);
        assert_eq!(n.seqs[0].id, "vibDep");
        assert_eq!(n.seqs[0].points.len(), 2);
        assert_eq!(
            (n.seqs[0].points[1].pos, n.seqs[0].points[1].elv),
            (65535, 64)
        );
        assert_eq!(n.seqs[1].id, "vibRate");
        assert_eq!(n.seqs[1].points[0].elv, 50);
        assert_eq!(n.seqs[2].id, "vibDep");
        assert_eq!(
            (n.seqs[2].points[0].pos, n.seqs[2].points[0].elv),
            (1234, 7)
        );
    }
}
