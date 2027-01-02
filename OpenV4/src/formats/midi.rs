//! Minimal Standard MIDI File parser (format 0/1, ticks, tempo, notes,
//! lyric meta events).

use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct MidiNote {
    pub start_tick: u32,
    pub end_tick: u32,
    pub midi: u8,
    pub velocity: u8,
    pub lyric: String,
}

#[derive(Debug, Clone)]
pub struct MidiTrack {
    pub name: String,
    pub notes: Vec<MidiNote>,
}

#[derive(Debug, Clone)]
pub struct MidiFile {
    pub division: u16,
    pub tempos: Vec<(u32, u32)>, // (tick, microseconds per quarter)
    pub tracks: Vec<MidiTrack>,
}

fn rd_u16(b: &[u8], o: &mut usize) -> u16 {
    let v = u16::from_be_bytes([b[*o], b[*o + 1]]);
    *o += 2;
    v
}
fn rd_u32(b: &[u8], o: &mut usize) -> u32 {
    let v = u32::from_be_bytes([b[*o], b[*o + 1], b[*o + 2], b[*o + 3]]);
    *o += 4;
    v
}
fn varlen(b: &[u8], o: &mut usize) -> u32 {
    let mut v = 0u32;
    loop {
        let c = b[*o];
        *o += 1;
        v = (v << 7) | u32::from(c & 0x7f);
        if c & 0x80 == 0 {
            return v;
        }
    }
}

pub fn parse_midi(data: &[u8]) -> Result<MidiFile, String> {
    if data.len() < 14 || &data[0..4] != b"MThd" {
        return Err("not MThd".into());
    }
    let mut o = 4usize;
    let _hlen = rd_u32(data, &mut o);
    let _fmt = rd_u16(data, &mut o);
    let ntrk = rd_u16(data, &mut o) as usize;
    let division = rd_u16(data, &mut o);
    let mut tempos: Vec<(u32, u32)> = Vec::new();
    let mut tracks = Vec::new();
    for _ in 0..ntrk {
        if o + 8 > data.len() {
            break;
        }
        let tag = &data[o..o + 4];
        o += 4;
        let len = rd_u32(data, &mut o) as usize;
        if tag != b"MTrk" {
            o += len;
            continue;
        }
        let end = (o + len).min(data.len());
        let body = &data[o..end];
        o = end;
        let mut p = 0usize;
        let mut tick = 0u32;
        let mut running = 0u8;
        let mut name = String::new();
        let mut open: BTreeMap<u8, (u32, u8, u8, String)> = BTreeMap::new();
        let mut notes: Vec<MidiNote> = Vec::new();
        let mut pending_lyric: Option<(u32, String)> = None;
        while p < body.len() {
            let dt = varlen(body, &mut p);
            tick = tick.wrapping_add(dt);
            if p >= body.len() {
                break;
            }
            let mut b = body[p];
            if b & 0x80 != 0 {
                p += 1;
                running = b;
            } else {
                b = running;
            }
            if b == 0xff {
                if p >= body.len() {
                    break;
                }
                let typ = body[p];
                p += 1;
                let ln = varlen(body, &mut p) as usize;
                let end2 = (p + ln).min(body.len());
                let d = &body[p..end2];
                p = end2;
                match typ {
                    0x51 if d.len() >= 3 => {
                        let us = (u32::from(d[0]) << 16) | (u32::from(d[1]) << 8) | u32::from(d[2]);
                        tempos.push((tick, us));
                    }
                    0x03 => {
                        if let Ok(s) = std::str::from_utf8(d) {
                            name = s.to_string();
                        }
                    }
                    0x05 => {
                        if let Ok(s) = std::str::from_utf8(d) {
                            pending_lyric = Some((tick, s.to_string()));
                        }
                    }
                    _ => {}
                }
            } else if b == 0xf0 || b == 0xf7 {
                let ln = varlen(body, &mut p) as usize;
                p = (p + ln).min(body.len());
            } else if b == 0xc0 || b == 0xd0 {
                p = (p + 1).min(body.len());
            } else {
                let hi = b >> 4;
                let ch = b & 0x0f;
                if hi == 0x9 || hi == 0x8 {
                    if p + 1 >= body.len() {
                        break;
                    }
                    let d1 = body[p];
                    let d2 = body[p + 1];
                    p += 2;
                    if hi == 0x9 && d2 > 0 {
                        let lyric = if let Some((lt, ls)) = &pending_lyric {
                            if *lt == tick {
                                ls.clone()
                            } else {
                                String::new()
                            }
                        } else {
                            String::new()
                        };
                        if pending_lyric
                            .as_ref()
                            .map(|(lt, _)| *lt == tick)
                            .unwrap_or(false)
                        {
                            pending_lyric = None;
                        }
                        open.insert(ch, (tick, d1, d2, lyric));
                    } else if let Some((st, midi, vel, lyr)) = open.remove(&ch) {
                        if midi == d1 {
                            notes.push(MidiNote {
                                start_tick: st,
                                end_tick: tick,
                                midi,
                                velocity: vel,
                                lyric: lyr,
                            });
                        }
                    }
                } else if hi == 0xe {
                    p += 2;
                } else if p + 1 < body.len() {
                    p += 2;
                } else {
                    break;
                }
            }
        }
        // Any notes still open at track end (use last tick as end).
        let mut max_tick = tick;
        for n in &notes {
            max_tick = max_tick.max(n.end_tick);
        }
        for (_, (st, midi, vel, lyr)) in open {
            notes.push(MidiNote {
                start_tick: st,
                end_tick: max_tick.max(st + division as u32 / 4),
                midi,
                velocity: vel,
                lyric: lyr,
            });
        }
        notes.sort_by_key(|n| (n.start_tick, n.end_tick));
        tracks.push(MidiTrack { name, notes });
    }
    tempos.sort_by_key(|t| t.0);
    if tempos.is_empty() {
        tempos.push((0, 500_000));
    }
    Ok(MidiFile {
        division,
        tempos,
        tracks,
    })
}

impl MidiFile {
    /// Convert a tick to seconds using the tempo map.
    pub fn tick_to_sec(&self, tick: u32) -> f64 {
        let mut t = 0.0f64;
        let div = f64::from(self.division);
        let mut last_tick = 0u32;
        let mut tempo = 500_000u32;
        for &(tt, us) in &self.tempos {
            if tt >= tick {
                break;
            }
            t += f64::from(tt - last_tick) / div * f64::from(tempo) / 1e6;
            last_tick = tt;
            tempo = us;
        }
        t + f64::from(tick - last_tick) / div * f64::from(tempo) / 1e6
    }
}
