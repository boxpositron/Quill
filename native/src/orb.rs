//! The assistant's thinking orb: the `thinking-orbs` package's geometry (MIT,
//! Jakub Antalik), ported from its engine so each frame is the same set of dots
//! the web's canvas paints. A frame is pure math over (size, t, options); the
//! web scales `t` by the preset's speed and paints dots far to near, mirroring
//! the ink on dark themes. Held to the package's own output (`qa/orb-cases.mjs`).

use std::collections::HashMap;

pub type Opts = HashMap<&'static str, f64>;

#[derive(Clone, Debug, PartialEq)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub r: f64,
    /// Ink value: 0 is the darkest ink on paper, mirrored on dark themes.
    pub white: f64,
    pub a: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub white: f64,
    pub a: f64,
    pub w: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub dots: Vec<Dot>,
    pub lines: Vec<Line>,
}

/// `Math.round`: halves go up, as JavaScript rounds them.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn get(o: &Opts, key: &str, default: f64) -> f64 {
    o.get(key).copied().unwrap_or(default)
}

fn lerp(a: f64, b: f64, f: f64) -> f64 {
    a + (b - a) * f
}

fn frac(x: f64) -> f64 {
    x - x.floor()
}

/// Deterministic hash in [0, 1).
fn hash_d(a: f64, b: f64) -> f64 {
    let h = (a * 12.9898 + b * 78.233).sin() * 43758.5453;
    h - h.floor()
}

/// Value noise on a 2D lattice.
fn vnoise(x: f64, y: f64) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (mut fx, mut fy) = (x - xi, y - yi);
    fx = fx * fx * (3.0 - 2.0 * fx);
    fy = fy * fy * (3.0 - 2.0 * fy);
    let a = hash_d(xi, yi);
    let b = hash_d(xi + 1.0, yi);
    let c = hash_d(xi, yi + 1.0);
    let d = hash_d(xi + 1.0, yi + 1.0);
    a + (b - a) * fx + (c - a) * fy + (a - b - c + d) * fx * fy
}

/// Stable directions on a unit sphere (Fibonacci lattice).
fn fib_dir(i: f64, n: f64) -> [f64; 3] {
    let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
    let y = 1.0 - 2.0 * (i + 0.5) / n;
    let rad = (1.0 - y * y).sqrt();
    let a = i * golden;
    [rad * a.cos(), y, rad * a.sin()]
}

fn angle_delta(a: f64, b: f64) -> f64 {
    (a - b).sin().atan2((a - b).cos())
}

/// Spin, tilt and an orthographic projection.
fn make_proj(yaw: f64, tilt: f64, cx: f64, cy: f64, scale: f64) -> impl Fn(f64, f64, f64) -> [f64; 3] {
    let (st, ct, sy, cyw) = (tilt.sin(), tilt.cos(), yaw.sin(), yaw.cos());
    move |x, y, z| {
        let x1 = x * cyw + z * sy;
        let z1 = -x * sy + z * cyw;
        let y1 = y * ct - z1 * st;
        let z2 = y * st + z1 * ct;
        [cx + x1 * scale, cy - y1 * scale, z2]
    }
}

/// Dot radii were tuned for a 300pt frame; sub-linear scaling keeps small orbs legible.
fn radius_scale(size: f64, pow: f64) -> f64 {
    (size / 300.0).powf(pow)
}

/// `finalizeFrame`: drop what cannot be seen, clamp radii, z-sort far to near.
fn finalize(dots: Vec<Dot>, lines: Vec<Line>, r_min: Option<f64>) -> Frame {
    let r_min = r_min.unwrap_or(0.3);
    let mut visible: Vec<Dot> = dots
        .into_iter()
        .filter(|d| d.a >= 0.02)
        .map(|mut d| {
            d.r = d.r.max(r_min);
            d
        })
        .collect();
    visible.sort_by(|a, b| a.z.total_cmp(&b.z));
    Frame { dots: visible, lines: lines.into_iter().filter(|l| l.a >= 0.02).collect() }
}

fn dot(x: f64, y: f64, z: f64, r: f64, white: f64, a: f64) -> Dot {
    Dot { x, y, z, r, white, a }
}

const COUNT_PAIRS: [(&str, &str); 3] = [("latRings", "lonDensity"), ("rings", "lonDensity"), ("lanes", "segs")];
const COUNT_KEYS: [&str; 5] = ["orbitN", "ghostN", "nodeN", "strandN", "signals"];
const RADIUS_KEYS: [&str; 9] =
    ["rBase", "rDepth", "rActive", "rDot", "ghostR", "partR", "partRDepth", "nodeR", "nodeRDepth"];

fn scale_counts(opts: &Opts, scale: f64) -> Opts {
    let mut out = opts.clone();
    let mut done: Vec<&str> = Vec::new();
    let rt = scale.sqrt();
    for (a, b) in COUNT_PAIRS {
        if let (Some(va), Some(vb)) = (out.get(a).copied(), out.get(b).copied())
            && !done.contains(&a)
            && !done.contains(&b)
        {
            out.insert(a, js_round(va * rt).max(2.0));
            out.insert(b, js_round(vb * rt).max(2.0));
            done.extend([a, b]);
        }
    }
    for k in COUNT_KEYS {
        if let Some(v) = out.get(k).copied()
            && v != 0.0
            && !done.contains(&k)
        {
            out.insert(k, js_round(v * scale).max(1.0));
        }
    }
    if let Some(v) = out.get("iconD").copied() {
        out.insert("iconD", (v * scale).max(0.02));
    }
    out
}

fn scale_radii(opts: &Opts, scale: f64) -> Opts {
    let mut out = opts.clone();
    for k in RADIUS_KEYS {
        if let Some(v) = out.get(k).copied() {
            out.insert(k, v * scale);
        }
    }
    out.insert("rSizeMul", get(&out, "rSizeMul", 1.0) * scale);
    out
}

fn base_profile(mode: &str) -> Opts {
    let pairs: &[(&'static str, f64)] = match mode {
        "globe" => &[
            ("latRings", 17.0),
            ("lonDensity", 44.0),
            ("rBase", 0.6),
            ("rDepth", 1.7),
            ("rBoost", 1.0),
            ("inkFar", 0.62),
            ("inkSpan", 0.54),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        "orbits" => &[
            ("orbitN", 12.0),
            ("ghostN", 40.0),
            ("ghostR", 0.9),
            ("ghostA", 0.5),
            ("particles", 3.0),
            ("partR", 1.2),
            ("partRDepth", 1.6),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        "rubik" => &[
            ("latRings", 15.0),
            ("lonDensity", 40.0),
            ("moveCount", 14.0),
            ("rBase", 0.6),
            ("rDepth", 1.7),
            ("rActive", 0.3),
            ("inkFar", 0.62),
            ("inkSpan", 0.54),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        "wave" => {
            &[("rings", 15.0), ("lonDensity", 40.0), ("rBase", 0.6), ("rDepth", 1.7), ("rsPow", 0.6), ("rMin", 0.3)]
        }
        "web" => &[
            ("nodeN", 30.0),
            ("thr", 0.72),
            ("signals", 5.0),
            ("nodeR", 1.4),
            ("nodeRDepth", 1.8),
            ("lineW", 0.8),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        "braid" => &[
            ("strandN", 52.0),
            ("turns", 3.0),
            ("ghostN", 150.0),
            ("rBase", 1.2),
            ("rDepth", 1.8),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        "ribbon" => &[
            ("lanes", 5.0),
            ("segs", 88.0),
            ("ghostN", 150.0),
            ("rBase", 1.1),
            ("rDepth", 1.7),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        "ring" => &[
            ("lanes", 5.0),
            ("segs", 88.0),
            ("ghostN", 0.0),
            ("faceOn", 1.0),
            ("rBase", 1.1),
            ("rDepth", 1.7),
            ("rsPow", 0.6),
            ("rMin", 0.3),
        ],
        _ => &[("rDot", 0.021), ("iconD", 1.0), ("rMin", 0.25)],
    };
    pairs.iter().copied().collect()
}

/// `STATE_TO_MODE`.
fn mode_of(state: &str) -> &'static str {
    match state {
        "searching" => "globe",
        "solving" => "rubik",
        "listening" => "wave",
        "connecting" => "web",
        "weaving" => "braid",
        "composing" => "ribbon",
        "breathing" => "ring",
        "shaping" => "morph",
        _ => "orbits",
    }
}

/// The package's 64px preset for a mode: speed, count and size multipliers, extras.
fn preset_64(mode: &str) -> (f64, f64, f64, &'static [(&'static str, f64)]) {
    match mode {
        "globe" => (2.015, 0.42, 1.15, &[("scanMul", 4.08), ("dimBase", 0.45)]),
        "rubik" => (1.82, 0.35, 1.05, &[]),
        "wave" => (4.388, 0.341, 1.0, &[]),
        "web" => (3.315, 1.35, 0.95, &[]),
        "braid" => (1.625, 0.5, 1.0, &[]),
        "ribbon" => (2.34, 0.25, 0.85, &[("spin", 0.0), ("bandMul", 3.9), ("wobMul", 1.0)]),
        "ring" => (3.24, 0.25, 0.956, &[("spin", 0.0), ("bandMul", 3.627), ("wobMul", 0.368)]),
        "morph" => (2.405, 0.702, 0.395, &[("spread", 1.45)]),
        _ => (1.885, 1.0, 1.0, &[]),
    }
}

/// `resolvePreset(state, 64)`: the mode, its speed and its options.
pub fn resolve(state: &str) -> (&'static str, f64, Opts) {
    let mode = mode_of(state);
    let (speed, count, size, extra) = preset_64(mode);
    let mut opts = base_profile(mode);
    if count != 1.0 {
        opts = scale_counts(&opts, count);
    }
    if size != 1.0 {
        opts = scale_radii(&opts, size);
    }
    opts.extend(extra.iter().copied());
    (mode, speed, opts)
}

/// `MODE_FRAMES[mode](size, t, opts)`.
pub fn frame(mode: &str, size: f64, t: f64, o: &Opts) -> Frame {
    match mode {
        "globe" => frame_globe(size, t, o),
        "rubik" => frame_rubik(size, t, o),
        "wave" => frame_wave(size, t, o),
        "web" => frame_web(size, t, o),
        "braid" => frame_braid(size, t, o),
        "ribbon" | "ring" => frame_ribbon(size, t, o),
        "morph" => frame_morph(size, t, o),
        _ => frame_orbits(size, t, o),
    }
}

fn frame_braid(size: f64, t: f64, o: &Opts) -> Frame {
    let (cx, cy) = (size / 2.0, size / 2.0);
    let big_r = size / 2.0 * 0.76;
    let pt = make_proj(t * 0.4, 0.3, cx, cy, 1.0);
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let mut dots = Vec::new();
    let ghost_n = get(o, "ghostN", 150.0);
    for i in 0..ghost_n as usize {
        let d = fib_dir(i as f64, ghost_n);
        let [px, py, z] = pt(d[0] * big_r, d[1] * big_r, d[2] * big_r);
        let depth = (z / big_r + 1.0) / 2.0;
        dots.push(dot(px, py, z, 0.8 * rs, 0.78, 0.1 + 0.22 * depth));
    }
    let strand_n = get(o, "strandN", 52.0);
    let turns = get(o, "turns", 3.0);
    for s in 0..3 {
        let phase = s as f64 / 3.0 * 2.0 * std::f64::consts::PI;
        for i in 0..strand_n as usize {
            let u = (frac(i as f64 / strand_n + t * 0.045) * 2.0 - 1.0) * 0.96;
            let surf = (1.0 - u * u).max(0.0).sqrt();
            let end_fade = ((1.0 - u.abs()) / 0.1).min(1.0);
            let a = u * std::f64::consts::PI * turns + phase;
            let weave = 1.0 + 0.075 * (u * std::f64::consts::PI * turns * 2.0 + phase * 2.0 + t * 0.8).sin();
            let rr = surf * big_r * weave;
            let [px, py, zr] = pt(a.cos() * rr, u * big_r * weave, a.sin() * rr);
            let depth = (zr / big_r + 1.0) / 2.0;
            dots.push(dot(
                px,
                py,
                zr,
                (get(o, "rBase", 1.2) + get(o, "rDepth", 1.8) * depth) * rs,
                0.55 - 0.45 * depth,
                end_fade * (0.45 + 0.55 * depth),
            ));
        }
    }
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

struct Cycle {
    amount: Vec<f64>,
    active: Option<usize>,
}

fn solve_cycle(time: f64, count: usize, slot_dur: f64, rest: f64) -> Cycle {
    let cyc = 2.0 * count as f64 * slot_dur + rest;
    let tc = time % cyc;
    let mut amount = vec![0.0; count];
    let mut active = None;
    if tc < 2.0 * count as f64 * slot_dur {
        let slot = (tc / slot_dur).floor() as usize;
        let p = (tc - slot as f64 * slot_dur) / slot_dur;
        let cl = (p / 0.7).min(1.0);
        let ep = 1.0 - (1.0 - cl).powi(3);
        if slot < count {
            amount[..slot].fill(1.0);
            amount[slot] = ep;
            active = Some(slot);
        } else {
            let u = 2 * count - 1 - slot;
            amount[..u].fill(1.0);
            amount[u] = 1.0 - ep;
            active = Some(u);
        }
    }
    Cycle { amount, active }
}

struct Move {
    axis: u8,
    lo: f64,
    hi: f64,
    ang: f64,
}

fn make_moves(count: usize) -> Vec<Move> {
    (0..count)
        .map(|i| {
            let i = i as f64;
            let axis = (hash_d(i, 2.3) * 3.0).floor().min(2.0) as u8;
            let lo = -1.0 + 0.5 * (hash_d(i, 5.9) * 4.0).floor().min(3.0);
            let dir = if hash_d(i, 7.7) < 0.5 { 1.0 } else { -1.0 };
            Move { axis, lo, hi: lo + 0.5, ang: dir * std::f64::consts::PI / 2.0 }
        })
        .collect()
}

fn apply_moves([mut x, mut y, mut z]: [f64; 3], moves: &[Move], sc: &Cycle) -> ([f64; 3], bool) {
    let mut in_active = false;
    for (i, mv) in moves.iter().enumerate() {
        if sc.amount[i] <= 0.0 {
            continue;
        }
        let coord = match mv.axis {
            0 => x,
            1 => y,
            _ => z,
        };
        if coord < mv.lo || coord >= mv.hi {
            continue;
        }
        if sc.active == Some(i) {
            in_active = true;
        }
        let a = mv.ang * sc.amount[i];
        let (ca, sa) = (a.cos(), a.sin());
        match mv.axis {
            0 => {
                let y2 = y * ca - z * sa;
                z = y * sa + z * ca;
                y = y2;
            }
            1 => {
                let x2 = x * ca + z * sa;
                z = -x * sa + z * ca;
                x = x2;
            }
            _ => {
                let x2 = x * ca - y * sa;
                y = x * sa + y * ca;
                x = x2;
            }
        }
    }
    ([x, y, z], in_active)
}

/// The sphere's latitude rings, each with longitudes in proportion to its circumference.
fn sphere(lat_rings: f64, lon_density: f64, mut each: impl FnMut(usize, f64, f64, f64, f64)) {
    for li in 0..=lat_rings as usize {
        let lat = -std::f64::consts::PI / 2.0 + li as f64 / lat_rings * std::f64::consts::PI;
        let (cos_lat, sin_lat) = (lat.cos(), lat.sin());
        let lon_count = js_round(cos_lat.abs() * lon_density).max(1.0);
        for lj in 0..lon_count as usize {
            let lon = lj as f64 / lon_count * 2.0 * std::f64::consts::PI;
            each(li, lon, cos_lat, sin_lat, lon_count);
        }
    }
}

fn frame_globe(size: f64, t: f64, o: &Opts) -> Frame {
    let spin = 0.5;
    let (cx, cy) = (size / 2.0, size / 2.0);
    let radius = size / 2.0 * 0.82;
    let tilt = 0.4 + 0.06 * (t * 0.35).sin();
    let pt = make_proj(t * spin, tilt, cx, cy, radius);
    let scan = t * (spin + (1.7 - spin) * get(o, "scanMul", 1.0));
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let dim_base = get(o, "dimBase", 1.0);
    let mut dots = Vec::new();
    sphere(get(o, "latRings", 17.0), get(o, "lonDensity", 44.0), |_, lon, cos_lat, sin_lat, _| {
        let [px, py, z] = pt(cos_lat * lon.cos(), sin_lat, cos_lat * lon.sin());
        let depth = (z + 1.0) / 2.0;
        let d = angle_delta(lon + t * spin, scan);
        let boost = (-(d * d) / 0.18).exp() * z.max(0.0);
        dots.push(dot(
            px,
            py,
            z,
            (get(o, "rBase", 0.6) + get(o, "rDepth", 1.7) * depth + get(o, "rBoost", 1.0) * boost) * rs,
            get(o, "inkFar", 0.62) - get(o, "inkSpan", 0.54) * depth,
            dim_base + (1.0 - dim_base) * boost.min(1.0),
        ));
    });
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

fn frame_rubik(size: f64, t: f64, o: &Opts) -> Frame {
    let (cx, cy) = (size / 2.0, size / 2.0);
    let big_r = size / 2.0 * 0.82;
    let pt = make_proj(t * 0.55, 0.35 + 0.1 * (t * 0.9).sin(), cx, cy, big_r);
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let move_count = get(o, "moveCount", 14.0) as usize;
    let moves = make_moves(move_count);
    let sc = solve_cycle(t, move_count, 0.42, 1.2);
    let mut dots = Vec::new();
    sphere(get(o, "latRings", 15.0), get(o, "lonDensity", 40.0), |_, lon, cos_lat, sin_lat, _| {
        let ([x, y, z], in_active) = apply_moves([cos_lat * lon.cos(), sin_lat, cos_lat * lon.sin()], &moves, &sc);
        let [px, py, zr] = pt(x, y, z);
        let depth = (zr + 1.0) / 2.0;
        dots.push(dot(
            px,
            py,
            zr,
            (get(o, "rBase", 0.6)
                + get(o, "rDepth", 1.7) * depth
                + if in_active { get(o, "rActive", 0.3) } else { 0.0 })
                * rs,
            get(o, "inkFar", 0.62) - get(o, "inkSpan", 0.54) * depth - if in_active { 0.14 } else { 0.0 },
            1.0,
        ));
    });
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

fn frame_wave(size: f64, t: f64, o: &Opts) -> Frame {
    let (cx, cy) = (size / 2.0, size / 2.0);
    let big_r = size / 2.0 * 0.874;
    let pt = make_proj(t * 0.18, 0.38, cx, cy, 1.0);
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let mut dots = Vec::new();
    sphere(get(o, "rings", 15.0), get(o, "lonDensity", 40.0), |ri, lon, cos_lat, sin_lat, _| {
        let ri = ri as f64;
        let w = 0.62 * (t * 2.1 - ri * 0.52).sin() + 0.38 * (t * 1.27 + ri * 0.83).sin();
        let rr = big_r * (0.88 + 0.105 * w);
        let [px, py, z] = pt(cos_lat * lon.cos() * rr, sin_lat * rr, cos_lat * lon.sin() * rr);
        let depth = (z / big_r + 1.0) / 2.0;
        let crest = w.max(0.0);
        dots.push(dot(
            px,
            py,
            z,
            (get(o, "rBase", 0.6) + get(o, "rDepth", 1.7) * depth) * (1.0 + 0.4 * crest) * rs,
            0.66 - 0.56 * depth - 0.1 * crest,
            1.0,
        ));
    });
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

fn smooth_e(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

/// A point `f` of the way round a closed polygon.
fn poly_path(verts: &[[f64; 2]], f: f64) -> [f64; 2] {
    let v = verts.len();
    let lengths: Vec<f64> =
        (0..v).map(|i| (verts[(i + 1) % v][0] - verts[i][0]).hypot(verts[(i + 1) % v][1] - verts[i][1])).collect();
    let total: f64 = lengths.iter().sum();
    let mut target = f * total;
    let mut i = 0;
    while target > lengths[i] && i < v - 1 {
        target -= lengths[i];
        i += 1;
    }
    let (a, b) = (verts[i], verts[(i + 1) % v]);
    let ff = if lengths[i] != 0.0 { (target / lengths[i]).min(1.0) } else { 0.0 };
    [a[0] + (b[0] - a[0]) * ff, a[1] + (b[1] - a[1]) * ff]
}

/// `CYCLE`: a circle, a triangle and a square, each as a point `f` of the way round.
fn shape(k: usize, f: f64) -> [f64; 2] {
    match k {
        0 => {
            let a = -std::f64::consts::PI / 2.0 + f * 2.0 * std::f64::consts::PI;
            [a.cos() * 0.24, a.sin() * 0.24]
        }
        1 => poly_path(&[[0.0, -0.26], [0.24, 0.16], [-0.24, 0.16]], f),
        _ => poly_path(&[[0.0, -0.2], [0.2, -0.2], [0.2, 0.2], [-0.2, 0.2], [-0.2, -0.2]], f),
    }
}

fn frame_morph(size: f64, t: f64, o: &Opts) -> Frame {
    const K: usize = 3;
    const HOLD: f64 = 1.4;
    const MORPH: f64 = 0.9;
    const SEG: f64 = HOLD + MORPH;
    const M: usize = 160;
    let tc = t % (SEG * K as f64);
    let held = o.get("shape").copied().filter(|s| *s >= 0.0 && *s < K as f64).map(|s| s.floor() as usize);
    let k = held.unwrap_or((tc / SEG).floor() as usize);
    let local = if held.is_some() { t % SEG } else { tc - k as f64 * SEG };
    let m = if held.is_some() || local <= HOLD { 0.0 } else { smooth_e((local - HOLD) / MORPH) };
    let sprd = get(o, "spread", 1.0);
    let next = if held.is_some() { k } else { (k + 1) % K };
    let pts: Vec<[f64; 2]> = (0..M)
        .map(|i| {
            let f = i as f64 / M as f64;
            let (a, b) = (shape(k, f), shape(next, f));
            [(a[0] + (b[0] - a[0]) * m) * sprd, (a[1] + (b[1] - a[1]) * m) * sprd]
        })
        .collect();
    let lengths: Vec<f64> =
        (0..M).map(|i| (pts[(i + 1) % M][0] - pts[i][0]).hypot(pts[(i + 1) % M][1] - pts[i][1])).collect();
    let total: f64 = lengths.iter().sum();
    let n = js_round(34.0 * get(o, "iconD", 1.0)).max(6.0) as usize;
    let re = get(o, "rDot", 0.021) * 1.35 * sprd;
    let pulse = 1.0 + 0.02 * (local * 3.1).sin();
    let c2 = size / 2.0;
    let (mut seg, mut acc) = (0usize, 0.0);
    let mut dots = Vec::new();
    for k2 in 0..n {
        let target = k2 as f64 / n as f64 * total;
        while acc + lengths[seg] < target && seg < M - 1 {
            acc += lengths[seg];
            seg += 1;
        }
        let (a, b) = (pts[seg], pts[(seg + 1) % M]);
        let f = if lengths[seg] != 0.0 { ((target - acc) / lengths[seg]).min(1.0) } else { 0.0 };
        let x = (a[0] + (b[0] - a[0]) * f) * pulse;
        let y = (a[1] + (b[1] - a[1]) * f) * pulse;
        dots.push(dot(c2 + x * size, c2 + y * size, 0.0, (re * size).max(0.35), 0.1, 1.0));
    }
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

fn frame_orbits(size: f64, t: f64, o: &Opts) -> Frame {
    let (cx, cy) = (size / 2.0, size / 2.0);
    let big_r = size / 2.0 * 0.82;
    let pt = make_proj(t * 0.12, 0.3, cx, cy, 1.0);
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let mut dots = Vec::new();
    let ghost_n = get(o, "ghostN", 40.0);
    let particles = get(o, "particles", 3.0);
    for orb in 0..get(o, "orbitN", 12.0) as usize {
        let orb = orb as f64;
        let (h1, h2, h3) = (hash_d(orb, 1.7), hash_d(orb, 5.2), hash_d(orb, 8.9));
        let ro = big_r * (0.45 + 0.52 * h1);
        let th = h1 * 2.0 * std::f64::consts::PI;
        let phi = (2.0 * h2 - 1.0).acos();
        let (nx, ny, nz) = (phi.sin() * th.cos(), phi.cos(), phi.sin() * th.sin());
        let (mut ux, mut uy, uz) = (-ny, nx, 0.0);
        let ul = (ux * ux + uy * uy).sqrt().max(1e-6);
        ux /= ul;
        uy /= ul;
        let (vx, vy, vz) = (ny * uz - nz * uy, nz * ux - nx * uz, nx * uy - ny * ux);
        let speed = (0.25 + 0.55 * h3) * if h3 > 0.5 { 1.0 } else { -1.0 };
        let at = |a: f64| {
            pt(
                (ux * a.cos() + vx * a.sin()) * ro,
                (uy * a.cos() + vy * a.sin()) * ro,
                (uz * a.cos() + vz * a.sin()) * ro,
            )
        };
        for k in 0..ghost_n as usize {
            let [px, py, z] = at(k as f64 / ghost_n * 2.0 * std::f64::consts::PI);
            let depth = (z / ro + 1.0) / 2.0;
            dots.push(dot(px, py, z, get(o, "ghostR", 0.9) * rs, 0.72, get(o, "ghostA", 0.5) * (0.4 + 0.6 * depth)));
        }
        for m in 0..particles as usize {
            let [px, py, z] = at(t * speed + m as f64 / particles * 2.0 * std::f64::consts::PI + h2 * 6.0);
            let depth = (z / ro + 1.0) / 2.0;
            dots.push(dot(
                px,
                py,
                z,
                (get(o, "partR", 1.2) + get(o, "partRDepth", 1.6) * depth) * rs,
                0.3 - 0.22 * depth,
                1.0,
            ));
        }
    }
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

fn frame_ribbon(size: f64, t: f64, o: &Opts) -> Frame {
    let (cx, cy) = (size / 2.0, size / 2.0);
    let big_r = size / 2.0 * 0.78;
    let spin = get(o, "spin", 1.0);
    let cam_tilt = 0.3;
    let pt = make_proj(t * 0.1 * spin, cam_tilt, cx, cy, 1.0);
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let face_on = get(o, "faceOn", 0.0) != 0.0;
    let mut dots = Vec::new();
    let ghost_n = get(o, "ghostN", 150.0);
    for i in 0..ghost_n as usize {
        let d = fib_dir(i as f64, ghost_n);
        let [px, py, z] = pt(d[0] * big_r, d[1] * big_r, d[2] * big_r);
        let depth = (z / big_r + 1.0) / 2.0;
        dots.push(dot(px, py, z, 0.8 * rs, 0.78, 0.1 + 0.22 * depth));
    }
    let ya = t * 0.24 * spin;
    let ta = if face_on { -cam_tilt } else { 0.55 + 0.3 * (t * 0.18).sin() * spin };
    let (ux, uy, uz) = (ya.cos(), 0.0, ya.sin());
    let (vx, vy, vz) = (-uz * ta.sin(), ta.cos(), ux * ta.sin());
    let (nx, ny, nz) = (uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
    let wob_mul = get(o, "wobMul", 1.0);
    let wob_amp = 0.23 * wob_mul;
    let base_r = if face_on { big_r / (1.0 + 0.85 * wob_amp) } else { big_r };
    let segs = get(o, "segs", 88.0);
    let lanes = js_round(get(o, "lanes", 5.0) * get(o, "bandMul", 1.0)).max(1.0);
    let half = (lanes - 1.0) / 2.0;
    for w in 0..lanes as usize {
        let w = w as f64;
        let lane_off = (w - half) * 0.075;
        let edge = (w - half).abs() / half.max(1.0);
        for k in 0..segs as usize {
            let a = k as f64 / segs * 2.0 * std::f64::consts::PI;
            let wob = (0.16 * (a * 3.0 - t * 1.7 + w * 0.22).sin() + 0.07 * (a * 5.0 + t * 1.1).sin()) * wob_mul;
            let radial = if face_on { 1.0 + wob } else { 1.0 };
            let off = if face_on { lane_off } else { lane_off + wob };
            let x = ux * a.cos() + vx * a.sin() + nx * off;
            let y = uy * a.cos() + vy * a.sin() + ny * off;
            let z = uz * a.cos() + vz * a.sin() + nz * off;
            let l = (x * x + y * y + z * z).sqrt();
            let rr = base_r * radial;
            let [px, py, zr] = pt(x / l * rr, y / l * rr, z / l * rr);
            let depth = (zr / big_r + 1.0) / 2.0;
            dots.push(dot(
                px,
                py,
                zr,
                (get(o, "rBase", 1.1) + get(o, "rDepth", 1.7) * depth) * (1.0 - 0.25 * edge) * rs,
                0.52 - 0.44 * depth + 0.18 * edge,
                0.4 + 0.6 * depth,
            ));
        }
    }
    finalize(dots, Vec::new(), o.get("rMin").copied())
}

fn frame_web(size: f64, t: f64, o: &Opts) -> Frame {
    let (cx, cy) = (size / 2.0, size / 2.0);
    let big_r = size / 2.0 * 0.8 * get(o, "spread", 1.0);
    let pt = make_proj(t * 0.12, 0.32, cx, cy, big_r);
    let rs = radius_scale(size, get(o, "rsPow", 0.6));
    let node_n = get(o, "nodeN", 30.0) as usize;
    let thr = get(o, "thr", 0.72);
    let (node_r, node_r_depth) = (get(o, "nodeR", 1.4), get(o, "nodeRDepth", 1.8));
    let nodes: Vec<[f64; 3]> = (0..node_n)
        .map(|i| {
            let d = fib_dir(i as f64, node_n as f64);
            let i = i as f64;
            let x = d[0] + 0.3 * (vnoise(i * 0.31 + 9.0, t * 0.24) - 0.5) * 2.0;
            let y = d[1] + 0.3 * (vnoise(i * 0.53 + 27.0, t * 0.21) - 0.5) * 2.0;
            let z = d[2] + 0.3 * (vnoise(i * 0.77 + 55.0, t * 0.27) - 0.5) * 2.0;
            let l = (x * x + y * y + z * z).sqrt();
            [x / l, y / l, z / l]
        })
        .collect();
    let mut lines = Vec::new();
    for i in 0..node_n {
        for j in i + 1..node_n {
            let (a, b) = (nodes[i], nodes[j]);
            let dist = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            if dist >= thr {
                continue;
            }
            let [x1, y1, z1] = pt(a[0], a[1], a[2]);
            let [x2, y2, z2] = pt(b[0], b[1], b[2]);
            let depth = ((z1 + z2) / 2.0 + 1.0) / 2.0;
            lines.push(Line {
                x1,
                y1,
                x2,
                y2,
                white: 0.42,
                a: (1.0 - dist / thr) * (0.3 + 0.55 * depth),
                w: (get(o, "lineW", 0.8) * rs).max(0.6),
            });
        }
    }
    let mut dots = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let [px, py, z] = pt(n[0], n[1], n[2]);
        let depth = (z + 1.0) / 2.0;
        let pulse = 1.0 + 0.25 * (t * 1.4 + i as f64 * 2.7).sin();
        dots.push(dot(px, py, z, (node_r + node_r_depth * depth) * pulse * rs, 0.55 - 0.45 * depth, 1.0));
    }
    for s in 0..get(o, "signals", 5.0) as usize {
        let s = s as f64;
        let seg = (t * 0.55 + s * 7.31).floor();
        let a = (hash_d(seg, s * 3.1 + 1.7) * node_n as f64).floor() as usize;
        let b = (hash_d(seg, s * 5.7 + 4.2) * node_n as f64).floor() as usize;
        if a == b {
            continue;
        }
        let f = frac(t * 0.55 + s * 7.31);
        let (x, y, z) =
            (lerp(nodes[a][0], nodes[b][0], f), lerp(nodes[a][1], nodes[b][1], f), lerp(nodes[a][2], nodes[b][2], f));
        let l = (x * x + y * y + z * z).sqrt().max(1e-6);
        let [px, py, zr] = pt(x / l, y / l, z / l);
        let depth = (zr + 1.0) / 2.0;
        dots.push(dot(px, py, zr, (node_r * 1.5 + node_r_depth * depth) * rs, 0.05, 0.5 + 0.5 * depth));
    }
    finalize(dots, lines, o.get("rMin").copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn near(a: f64, b: f64, what: &str) {
        assert!((a - b).abs() <= 1e-6 * (1.0 + b.abs()), "{what}: {a} against the package's {b}");
    }

    #[test]
    fn every_state_draws_the_packages_own_frames() {
        let cases: Value = serde_json::from_str(include_str!("orb_cases.json")).expect("qa/orb-cases.mjs");
        for (state, case) in cases.as_object().expect("states") {
            let (mode, speed, opts) = resolve(state);
            assert_eq!(mode, case["mode"], "{state}");
            near(speed, case["speed"].as_f64().expect("speed"), state);
            for (key, want) in case["opts"].as_object().expect("opts") {
                near(get(&opts, key, f64::NAN), want.as_f64().expect("number"), &format!("{state} {key}"));
            }
            assert_eq!(opts.len(), case["opts"].as_object().map_or(0, |o| o.len()), "{state}: the same options");
            for want in case["frames"].as_array().expect("frames") {
                let t = want["t"].as_f64().expect("t");
                let got = frame(mode, 64.0, t, &opts);
                let at = format!("{state} at t={t}");
                assert_eq!(got.dots.len() as u64, want["count"].as_u64().expect("count"), "{at}");
                assert_eq!(got.lines.len() as u64, want["lines"].as_u64().expect("lines"), "{at}");
                let rows: Vec<[f64; 6]> = got.dots.iter().map(|d| [d.x, d.y, d.z, d.r, d.white, d.a]).collect();
                for (i, row) in want["first"].as_array().expect("first").iter().enumerate() {
                    for (k, v) in row.as_array().expect("row").iter().enumerate() {
                        near(rows[i][k], v.as_f64().expect("v"), &format!("{at} dot {i} field {k}"));
                    }
                }
                let last = want["last"].as_array().expect("last");
                for (j, row) in last.iter().enumerate() {
                    let i = rows.len() - last.len() + j;
                    for (k, v) in row.as_array().expect("row").iter().enumerate() {
                        near(rows[i][k], v.as_f64().expect("v"), &format!("{at} dot {i} field {k}"));
                    }
                }
                for (k, v) in want["sums"].as_array().expect("sums").iter().enumerate() {
                    near(rows.iter().map(|r| r[k]).sum(), v.as_f64().expect("sum"), &format!("{at} sum {k}"));
                }
                let line_rows: Vec<[f64; 7]> =
                    got.lines.iter().map(|l| [l.x1, l.y1, l.x2, l.y2, l.white, l.a, l.w]).collect();
                for (k, v) in want["lineSums"].as_array().expect("lineSums").iter().enumerate() {
                    near(line_rows.iter().map(|r| r[k]).sum(), v.as_f64().expect("sum"), &format!("{at} line sum {k}"));
                }
            }
        }
    }
}
