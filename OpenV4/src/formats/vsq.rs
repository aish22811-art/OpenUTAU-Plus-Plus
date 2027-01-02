//! VSQ4 (VOCALOID4 VSQ) reader: VSQ4 stores the score stream inside a
//! Standard MIDI file as NRPN events (CC99=param, CC98=kind, CC6=MSB/value,
//! CC38=LSB/flag).  Note start times are the MIDI event ticks; note pitch,
//! velocity and duration come from kinds 2, 3 and 4; kinds 19.. hold the
//! phoneme-symbol rows (e.g. `k` + `a`, `k'` + `i`, `tS` + `i`).

#[derive(Debug, Clone)]
pub struct VsqNote {
    pub tick: u32,
    pub dur_ms: u32,
    pub midi: u8,
    pub velocity: u8,
    pub rows: Vec<String>,
}

fn rd_varlen(b: &[u8], p: &mut usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..4 {
        if *p >= b.len() {
            return None;
        }
        let c = b[*p];
        *p += 1;
        v = (v << 7) | u32::from(c & 0x7f);
        if c & 0x80 == 0 {
            return Some(v);
        }
    }
    Some(v)
}

#[derive(Clone)]
struct Cc {
    tick: u32,
    cc: u8,
    val: u8,
}
#[derive(Clone)]
struct Item {
    tick: u32,
    param: u8,
    kind: u8,
    msb: u8,
    lsb: Option<u8>,
}

fn collect_cc_track(body: &[u8], out: &mut Vec<Cc>) {
    let mut p = 0usize;
    let mut tick = 0u32;
    let mut running = 0u8;
    while p < body.len() {
        let Some(dt) = rd_varlen(body, &mut p) else {
            break;
        };
        tick = tick.wrapping_add(dt);
        if p >= body.len() {
            break;
        }
        let mut st = body[p];
        if st & 0x80 != 0 {
            p += 1;
            running = st;
        } else {
            st = running;
        }
        match st {
            0xff => {
                if p >= body.len() {
                    break;
                }
                let typ = body[p];
                p += 1;
                let Some(ln) = rd_varlen(body, &mut p) else {
                    break;
                };
                let end = (p + ln as usize).min(body.len());
                p = end;
                if typ == 0x2f {
                    break;
                }
            }
            0xf0 | 0xf7 => {
                let Some(ln) = rd_varlen(body, &mut p) else {
                    break;
                };
                p = (p + ln as usize).min(body.len());
            }
            _ => {
                let hi = st & 0xf0;
                match hi {
                    0x80 | 0x90 | 0xa0 | 0xb0 | 0xe0 => {
                        if p + 1 >= body.len() {
                            break;
                        }
                        let a = body[p];
                        let b = body[p + 1];
                        p += 2;
                        if hi == 0xb0 {
                            out.push(Cc {
                                tick,
                                cc: a,
                                val: b,
                            });
                        }
                    }
                    0xc0 | 0xd0 => {
                        if p >= body.len() {
                            break;
                        }
                        p += 1;
                    }
                    _ => {
                        // unknown/status bytes: skip one data byte if available
                        if p < body.len() {
                            p += 1;
                        }
                    }
                }
            }
        }
    }
}

pub fn parse_vsq4(data: &[u8]) -> Result<Vec<VsqNote>, String> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return Err("not an MThd VSQ file".into());
    }
    let ntrk = u16::from_be_bytes([data[10], data[11]]) as usize;
    let mut o = 14usize;
    let mut ccs: Vec<Cc> = Vec::new();
    for _ in 0..ntrk {
        if o + 8 > data.len() {
            break;
        }
        if &data[o..o + 4] != b"MTrk" {
            let ln =
                u32::from_be_bytes([data[o + 4], data[o + 5], data[o + 6], data[o + 7]]) as usize;
            o = (o + 8 + ln).min(data.len());
            continue;
        }
        let ln = u32::from_be_bytes([data[o + 4], data[o + 5], data[o + 6], data[o + 7]]) as usize;
        let body = &data[o + 8..(o + 8 + ln).min(data.len())];
        collect_cc_track(body, &mut ccs);
        o += 8 + ln;
    }
    let mut items: Vec<Item> = Vec::new();
    let mut param: Option<u8> = None;
    let mut cur: Option<Item> = None;
    for e in ccs {
        match e.cc {
            99 => {
                if let Some(it) = cur.take() {
                    items.push(it);
                }
                param = Some(e.val);
            }
            98 => {
                if let Some(it) = cur.take() {
                    items.push(it);
                }
                if let Some(pm) = param {
                    cur = Some(Item {
                        tick: e.tick,
                        param: pm,
                        kind: e.val,
                        msb: 0,
                        lsb: None,
                    });
                }
            }
            6 => {
                if cur.is_none() {
                    if let Some(pm) = param {
                        cur = Some(Item {
                            tick: e.tick,
                            param: pm,
                            kind: 0,
                            msb: 0,
                            lsb: None,
                        });
                    }
                }
                if let Some(it) = cur.as_mut() {
                    it.msb = e.val;
                }
            }
            38 => {
                if let Some(it) = cur.as_mut() {
                    it.lsb = Some(e.val);
                }
            }
            _ => {}
        }
    }
    if let Some(it) = cur.take() {
        items.push(it);
    }

    let mut groups: Vec<Vec<Item>> = Vec::new();
    let mut g: Vec<Item> = Vec::new();
    for it in items {
        if it.param != 0x50 {
            continue;
        }
        if it.kind == 0 && !g.is_empty() {
            groups.push(std::mem::take(&mut g));
        }
        let is_build = it.kind == 0x7f;
        g.push(it);
        if is_build && !g.is_empty() {
            groups.push(std::mem::take(&mut g));
        }
    }
    if !g.is_empty() {
        groups.push(g);
    }

    let mut out = Vec::new();
    for g in groups {
        let tick = g[0].tick;
        let mut midi: Option<u8> = None;
        let mut vel: Option<u8> = None;
        let mut dur: Option<u32> = None;
        let mut chars: Vec<(u8, Option<u8>)> = Vec::new();
        for it in &g {
            match it.kind {
                2 => midi = Some(it.msb),
                3 => vel = Some(it.msb),
                4 => dur = Some((u32::from(it.msb) << 7) | u32::from(it.lsb.unwrap_or(0))),
                k if (19..79).contains(&k) => chars.push((it.msb, it.lsb)),
                _ => {}
            }
        }
        let (Some(midi), Some(dur)) = (midi, dur) else {
            continue;
        };
        let mut rows: Vec<String> = Vec::new();
        let mut cur_row = String::new();
        for (ch, flag) in chars {
            if flag.is_some() && !cur_row.is_empty() {
                rows.push(std::mem::take(&mut cur_row));
            }
            if ch != 0 {
                cur_row.push(char::from_u32(u32::from(ch)).unwrap_or('?'));
            }
        }
        if !cur_row.is_empty() {
            rows.push(cur_row);
        }
        let rows: Vec<String> = rows.into_iter().filter(|r| !r.is_empty()).collect();
        if rows.is_empty() {
            continue;
        }
        out.push(VsqNote {
            tick,
            dur_ms: dur,
            midi,
            velocity: vel.unwrap_or(64),
            rows,
        });
    }
    out.sort_by_key(|n| n.tick);
    Ok(out)
}
