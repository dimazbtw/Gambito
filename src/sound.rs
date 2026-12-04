//! Board sounds, made in code when first needed (no sound files): struck wood as a few damped tones plus a short contact
//! noise, and a wooden bar, like a marimba's, for results and answers. Short and dry: a move lasts about 20 ms, because
//! it is heard hundreds of times a day. They are played through Windows' waveOut by one small thread that keeps the
//! sound device open only while there is something to play, so sounds overlap, start at once, and cost nothing at rest.
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(true);
static PACK: AtomicUsize = AtomicUsize::new(0);
static VOLUME: AtomicU32 = AtomicU32::new(80); // 0..100

pub fn on() -> bool { ON.load(Relaxed) }
pub fn set_on(v: bool) { ON.store(v, Relaxed); }
pub fn pack() -> usize { PACK.load(Relaxed).min(PACKS.len() - 1) }
pub fn set_pack(k: usize) { PACK.store(k, Relaxed); }
pub fn volume() -> u32 { VOLUME.load(Relaxed) }
pub fn set_volume(v: u32) { VOLUME.store(v.min(100), Relaxed); }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Snd { Move, Capture, Check, Castle, Promote, Start, Win, Lose, Draw, Right, Wrong, Notify, Tap }

const RATE: u32 = 44_100;

/// A kind of wood: its tones (Hz, strength, how many ms each takes to fade), the contact noise (strength, ms, how open
/// its low-pass is), and how much of the room comes back.
pub struct Pack { pub name: &'static str, tones: &'static [(f32, f32, f32)], noise: f32, noise_ms: f32, open: f32, gain: f32, room: f32 }
pub const PACKS: [Pack; 3] = [
    Pack { name: "Madeira seca", tones: &[(305.0, 0.95, 8.5), (690.0, 0.62, 7.0), (1240.0, 0.34, 4.5), (2350.0, 0.16, 2.4), (3900.0, 0.07, 1.2)], noise: 0.34, noise_ms: 1.0, open: 0.55, gain: 0.9, room: 0.0 },
    Pack { name: "Madeira maciça", tones: &[(158.0, 0.85, 24.0), (335.0, 0.8, 15.0), (735.0, 0.42, 9.0), (1420.0, 0.2, 5.0), (2700.0, 0.08, 2.5)], noise: 0.28, noise_ms: 1.4, open: 0.45, gain: 0.85, room: 0.16 },
    Pack { name: "Feltro", tones: &[(180.0, 0.95, 15.0), (390.0, 0.55, 10.0), (820.0, 0.16, 5.0)], noise: 0.16, noise_ms: 2.2, open: 0.14, gain: 0.95, room: 0.05 },
];

use std::f32::consts::TAU;

/// A piece landing on the board, `at` seconds in. `bright` above 1 brings out the high tones.
fn knock(o: &mut [f32], p: &Pack, at: f32, gain: f32, pitch: f32, bright: f32) {
    let start = (at * RATE as f32) as usize;
    let mut seed = 0x9e37_79b9u32 ^ (start as u32 + 1).wrapping_mul(0x0100_0193);
    let mut lp = 0.0f32;
    for i in 0..(0.16 * RATE as f32) as usize {
        let Some(s) = o.get_mut(start + i) else { break };
        let t = i as f32 / RATE as f32;
        let ms = t * 1000.0;
        let mut x = 0.0;
        for (k, &(f, a, d)) in p.tones.iter().enumerate() { x += a * bright.powi(k as i32) * (TAU * f * pitch * t + k as f32 * 0.7).sin() * (-ms / d).exp(); }
        seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;
        lp += (p.open * bright).min(0.95) * (noise - lp);
        x += p.noise * bright * 3.0 * lp * (-ms / p.noise_ms).exp();
        *s += 0.5 * gain * (ms / 0.25).min(1.0) * x;
    }
}

/// A wooden bar hit with a soft mallet: the tuned sound of the same family. `ms` is how long it rings.
fn bar(o: &mut [f32], at: f32, gain: f32, freq: f32, ms: f32) {
    let start = (at * RATE as f32) as usize;
    for (i, s) in o.iter_mut().skip(start).take((0.7 * RATE as f32) as usize).enumerate() {
        let t = i as f32 / RATE as f32;
        let m = t * 1000.0;
        let w = TAU * freq * t;
        *s += gain * (m / 0.8).min(1.0) * (w.sin() * (-m / ms).exp() + 0.3 * (3.93 * w).sin() * (-m / (ms * 0.22)).exp() + 0.07 * (9.2 * w).sin() * (-m / 6.0).exp());
    }
}

/// `v` is a small change of pitch (1 = none), so that a run of moves doesn't sound like a machine.
fn synth(p: &Pack, s: Snd, v: f32) -> Vec<f32> {
    let mut o = vec![0.0f32; (0.95 * RATE as f32) as usize];
    let w = &mut o[..];
    match s {
        Snd::Move => knock(w, p, 0.0, 1.0, v, 1.0),
        Snd::Capture => { knock(w, p, 0.0, 0.75, 1.75 * v, 1.35); knock(w, p, 0.021, 1.0, 1.08 * v, 1.15); } // piece on piece, then on the board
        Snd::Castle => { knock(w, p, 0.0, 0.9, 1.05, 1.0); knock(w, p, 0.095, 1.0, 0.94, 1.0); }
        Snd::Check => { knock(w, p, 0.0, 0.85, 1.12, 1.2); knock(w, p, 0.048, 0.95, 2.35, 1.5); }
        Snd::Promote => { knock(w, p, 0.0, 0.85, 1.0, 1.0); bar(w, 0.05, 0.26, 587.3, 70.0); bar(w, 0.115, 0.28, 880.0, 95.0); }
        Snd::Start => { bar(w, 0.0, 0.3, 293.7, 80.0); bar(w, 0.085, 0.32, 440.0, 110.0); }
        Snd::Win => { knock(w, p, 0.0, 0.5, 1.0, 1.0); for (k, f) in [392.0, 523.3, 659.3].into_iter().enumerate() { bar(w, k as f32 * 0.085, 0.27, f, if k == 2 { 170.0 } else { 90.0 }); } }
        Snd::Lose => { knock(w, p, 0.0, 0.4, 0.85, 1.0); for (k, f) in [392.0, 329.6, 261.6].into_iter().enumerate() { bar(w, k as f32 * 0.11, 0.28, f, if k == 2 { 170.0 } else { 95.0 }); } }
        Snd::Draw => { knock(w, p, 0.0, 0.4, 1.0, 1.0); bar(w, 0.0, 0.28, 392.0, 90.0); bar(w, 0.12, 0.28, 392.0, 150.0); }
        Snd::Right => { bar(w, 0.0, 0.28, 659.3, 60.0); bar(w, 0.07, 0.3, 987.8, 110.0); }
        Snd::Wrong => { bar(w, 0.0, 0.34, 196.0, 45.0); bar(w, 0.09, 0.36, 164.8, 60.0); }
        Snd::Notify => bar(w, 0.0, 0.26, 523.3, 120.0),
        Snd::Tap => knock(w, p, 0.0, 0.28, 1.5, 0.8),
    }
    if p.room > 0.0 { // three quiet, dull reflections: a piece on a heavy board in a small room
        let dry = o.clone();
        for (at, g) in [(0.0113, p.room), (0.0187, p.room * 0.7), (0.0291, p.room * 0.45)] {
            let mut lp = 0.0;
            for (s, d) in o.iter_mut().skip((at * RATE as f32) as usize).zip(&dry) { lp += 0.35 * (d - lp); *s += g * lp * 1.6; }
        }
    }
    for x in o.iter_mut() { *x = (*x * p.gain * 1.25).tanh() * 0.82; }
    let last = o.iter().rposition(|x| x.abs() > 8e-4).unwrap_or(0) + 1;
    o.truncate(last);
    o
}

#[cfg(windows)]
mod out {
    use super::*;
    use std::collections::HashMap;
    use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
    use std::sync::OnceLock;
    use std::time::Duration;

    #[repr(C)]
    struct WaveFormat { tag: u16, channels: u16, rate: u32, bytes_per_sec: u32, align: u16, bits: u16, extra: u16 }
    #[repr(C)]
    struct WaveHdr { data: *mut u8, len: u32, recorded: u32, user: usize, flags: u32, loops: u32, next: *mut WaveHdr, reserved: usize }
    type Handle = *mut std::ffi::c_void;
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutOpen(h: *mut Handle, device: u32, format: *const WaveFormat, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveOutPrepareHeader(h: Handle, hdr: *mut WaveHdr, size: u32) -> u32;
        fn waveOutUnprepareHeader(h: Handle, hdr: *mut WaveHdr, size: u32) -> u32;
        fn waveOutWrite(h: Handle, hdr: *mut WaveHdr, size: u32) -> u32;
        fn waveOutReset(h: Handle) -> u32;
        fn waveOutClose(h: Handle) -> u32;
    }
    const DONE: u32 = 1;
    const SIZE: u32 = std::mem::size_of::<WaveHdr>() as u32;

    /// One open output with the sound it is playing (or has played). Windows mixes them.
    struct Voice { h: Handle, hdr: Box<WaveHdr>, data: Vec<i16>, prepared: bool }
    impl Voice {
        fn open() -> Option<Voice> {
            let f = WaveFormat { tag: 1, channels: 1, rate: RATE, bytes_per_sec: RATE * 2, align: 2, bits: 16, extra: 0 };
            let mut h: Handle = std::ptr::null_mut();
            // SAFETY: `f` lives through the call; u32::MAX is WAVE_MAPPER (the default device); no callback
            let ok = unsafe { waveOutOpen(&mut h, u32::MAX, &f, 0, 0, 0) } == 0;
            ok.then(|| Voice { h, hdr: Box::new(WaveHdr { data: std::ptr::null_mut(), len: 0, recorded: 0, user: 0, flags: DONE, loops: 0, next: std::ptr::null_mut(), reserved: 0 }), data: vec![], prepared: false })
        }
        // Windows sets the flag from its own thread
        fn free(&self) -> bool { unsafe { std::ptr::read_volatile(&self.hdr.flags) & DONE != 0 } }
        /// Stops and lets go of the buffer, so it can be changed or dropped.
        fn stop(&mut self) {
            if std::mem::take(&mut self.prepared) { unsafe { waveOutReset(self.h); waveOutUnprepareHeader(self.h, &mut *self.hdr, SIZE); } }
        }
        fn play(&mut self, data: Vec<i16>) {
            self.stop();
            self.data = data;
            *self.hdr = WaveHdr { data: self.data.as_mut_ptr() as *mut u8, len: self.data.len() as u32 * 2, recorded: 0, user: 0, flags: 0, loops: 0, next: std::ptr::null_mut(), reserved: 0 };
            // SAFETY: the header (boxed) and the samples stay where they are until `stop`
            unsafe {
                self.prepared = waveOutPrepareHeader(self.h, &mut *self.hdr, SIZE) == 0;
                if !self.prepared || waveOutWrite(self.h, &mut *self.hdr, SIZE) != 0 { self.stop(); self.hdr.flags = DONE; }
            }
        }
    }
    impl Drop for Voice { fn drop(&mut self) { self.stop(); unsafe { waveOutClose(self.h); } } }

    pub enum Msg { Warm, Play(Snd, std::time::Instant) }

    fn run(rx: std::sync::mpsc::Receiver<Msg>) {
        let mut made: HashMap<(usize, Snd, u32), Vec<f32>> = HashMap::new();
        let mut voices: Vec<Voice> = vec![];
        let mut n = 0u32;
        let perf = std::env::var_os("GAMBITO_PERF").is_some();
        loop {
            // the device closes after 8 quiet seconds: an open one costs power and can keep the computer awake
            let msg = if voices.is_empty() { rx.recv().map_err(|_| RecvTimeoutError::Disconnected) } else { rx.recv_timeout(Duration::from_secs(8)) };
            let (s, asked) = match msg {
                Ok(Msg::Warm) => { if voices.is_empty() { voices.extend(Voice::open()); } continue; }
                Ok(Msg::Play(s, t)) => (s, t),
                Err(RecvTimeoutError::Timeout) => { voices.clear(); if perf { eprintln!("sound: device closed"); } continue; }
                Err(RecvTimeoutError::Disconnected) => return,
            };
            n = n.wrapping_add(1);
            let vary = if matches!(s, Snd::Move | Snd::Capture) { n % 3 } else { 0 };
            let p = pack();
            let x = made.entry((p, s, vary)).or_insert_with(|| synth(&PACKS[p], s, [1.0, 0.965, 1.035][vary as usize]));
            let g = (volume() as f32 / 100.0).powf(1.6) * 1.25 * 32_767.0; // the ear hears loudness on a curve
            let data: Vec<i16> = x.iter().map(|x| (x * g).clamp(-32_767.0, 32_767.0) as i16).collect();
            let i = match voices.iter().position(Voice::free) {
                Some(i) => i,
                None if voices.len() < 5 => { voices.extend(Voice::open()); if voices.is_empty() { continue; } voices.len() - 1 }
                None => (n % 5) as usize,
            };
            voices[i].play(data);
            if perf { eprintln!("sound {s:?}: with Windows {:.1} ms after it was asked for, voice {i} of {}, playing={}", asked.elapsed().as_secs_f64() * 1000.0, voices.len(), !voices[i].free()); }
        }
    }

    pub fn send(m: Msg) {
        static TX: OnceLock<Sender<Msg>> = OnceLock::new();
        let tx = TX.get_or_init(|| { let (tx, rx) = channel(); std::thread::spawn(move || run(rx)); tx });
        let _ = tx.send(m);
    }
}

/// Plays a sound over the ones still sounding. Silent when sounds are off.
pub fn play(s: Snd) {
    if !on() || volume() == 0 { return; }
    #[cfg(windows)]
    out::send(out::Msg::Play(s, std::time::Instant::now()));
    #[cfg(not(windows))]
    let _ = s;
}

/// A piece was picked up: opens the sound device, so the move that follows is heard without delay.
pub fn warm() {
    #[cfg(windows)]
    if on() && volume() > 0 { out::send(out::Msg::Warm); }
}

/// The sound of a move. `me` is the side the user plays (None: both, or somebody else's game).
pub fn for_move(before: &shakmaty::Chess, m: &shakmaty::Move, me: Option<shakmaty::Color>) -> Snd {
    use shakmaty::Position;
    let after = before.clone().play(m.clone()).ok();
    let is = |f: fn(&shakmaty::Chess) -> bool| after.as_ref().is_some_and(f);
    if is(|a| a.is_checkmate()) { if me.is_some_and(|c| c != before.turn()) { Snd::Lose } else { Snd::Win } }
    else if is(|a| a.is_game_over()) { Snd::Draw }
    else if is(|a| a.is_check()) { Snd::Check }
    else if m.is_promotion() { Snd::Promote }
    else if m.is_castle() { Snd::Castle }
    else if m.is_capture() { Snd::Capture }
    else { Snd::Move }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: [Snd; 13] = [Snd::Move, Snd::Capture, Snd::Check, Snd::Castle, Snd::Promote, Snd::Start, Snd::Win, Snd::Lose, Snd::Draw, Snd::Right, Snd::Wrong, Snd::Notify, Snd::Tap];

    /// How long it stays above a tenth of its loudest 10 ms.
    fn heard_ms(x: &[f32]) -> usize {
        let env: Vec<f32> = x.chunks(441).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).sqrt()).collect();
        let top = env.iter().cloned().fold(0.0, f32::max);
        env.iter().rposition(|e| *e > top * 0.1).map_or(0, |i| (i + 1) * 10)
    }

    #[test]
    fn sounds_are_audible_short_and_never_clip() {
        for p in &PACKS { for s in ALL {
            let x = synth(p, s, 1.0);
            let peak = x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.1 && peak < 0.82, "{} {s:?}: peak {peak}", p.name);
            assert!(x.len() < RATE as usize, "{} {s:?}: {} samples", p.name, x.len());
        } }
        assert!(heard_ms(&synth(&PACKS[0], Snd::Move, 1.0)) <= 30, "a dry move is a tick, not a note");
        assert!(heard_ms(&synth(&PACKS[0], Snd::Capture, 1.0)) <= 60);
    }

    #[test]
    fn the_end_sounds_different_for_the_winner_and_the_loser() {
        use shakmaty::{san::San, Chess, Color, Position};
        let mut pos = Chess::default();
        for s in ["f3", "e5", "g4"] { let m = s.parse::<San>().unwrap().to_move(&pos).unwrap(); pos = pos.play(m).unwrap(); }
        let mate = "Qh4".parse::<San>().unwrap().to_move(&pos).unwrap();
        assert_eq!(for_move(&pos, &mate, Some(Color::Black)), Snd::Win);
        assert_eq!(for_move(&pos, &mate, Some(Color::White)), Snd::Lose);
        assert_eq!(for_move(&pos, &mate, None), Snd::Win);
    }
}
