use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Cross-instance Yoke synchronization (like MRIcroGL's Yoke).
/// Uses a tiny shared state file in the OS temp directory so multiple running instances
/// of RuNii stay synchronized in world (mm) coordinates and 4D volume index
/// without opening network sockets or triggering firewall prompts.
pub struct YokeSync {
    pub enabled: bool,
    pid: u32,
    state_path: PathBuf,
    last_seen_token: u128,
    last_poll: Instant,
    range_path: PathBuf,
    last_seen_range_token: u128,
    last_range_poll: Instant,
}

#[derive(Clone, Copy, Debug)]
pub struct YokeState {
    pub world_mm: [f64; 3],
    pub vol_idx: usize,
    pub dim5_idx: usize,
}

impl YokeSync {
    pub fn new() -> Self {
        let state_path = std::env::temp_dir().join("runii_yoke_state.txt");
        let range_path = std::env::temp_dir().join("runii_range_sync.txt");
        let pid = std::process::id();
        let mut yoke = Self {
            enabled: true,
            pid,
            state_path,
            last_seen_token: 0,
            last_poll: Instant::now(),
            range_path,
            last_seen_range_token: 0,
            last_range_poll: Instant::now(),
        };
        yoke.sync_token();
        yoke.sync_range_token();
        yoke
    }

    pub fn publish_range(&mut self, min_val: f32, max_val: f32) {
        let now_ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let token = now_ns.max(self.last_seen_range_token + 1);
        self.last_seen_range_token = token;

        let payload = format!("{} {} {:.9} {:.9}\n", self.pid, token, min_val, max_val);
        let _ = fs::write(&self.range_path, payload);
    }

    pub fn poll_range(&mut self) -> Option<(f32, f32)> {
        if self.last_range_poll.elapsed().as_millis() < 50 {
            return None;
        }
        self.last_range_poll = Instant::now();

        let content = fs::read_to_string(&self.range_path).ok()?;
        let mut parts = content.split_whitespace();
        let pid: u32 = parts.next()?.parse().ok()?;
        let token: u128 = parts.next()?.parse().ok()?;
        let min_val: f32 = parts.next()?.parse().ok()?;
        let max_val: f32 = parts.next()?.parse().ok()?;

        if pid == self.pid || token <= self.last_seen_range_token {
            return None;
        }
        if !min_val.is_finite() || !max_val.is_finite() {
            return None;
        }
        self.last_seen_range_token = token;
        Some((min_val, max_val))
    }

    fn sync_range_token(&mut self) {
        if let Ok(content) = fs::read_to_string(&self.range_path) {
            let mut parts = content.split_whitespace();
            let _pid = parts.next();
            if let Some(tok_str) = parts.next() {
                if let Ok(tok) = tok_str.parse::<u128>() {
                    self.last_seen_range_token = tok;
                }
            }
        }
    }

    pub fn publish(&mut self, world_mm: [f64; 3], vol_idx: usize, dim5_idx: usize) {
        if !self.enabled {
            return;
        }
        let now_ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let token = now_ns.max(self.last_seen_token + 1);
        self.last_seen_token = token;

        let payload = format!(
            "{} {} {:.6} {:.6} {:.6} {} {}\n",
            self.pid, token, world_mm[0], world_mm[1], world_mm[2], vol_idx, dim5_idx
        );
        let _ = fs::write(&self.state_path, payload);
    }

    pub fn poll(&mut self) -> Option<YokeState> {
        if !self.enabled {
            return None;
        }
        if self.last_poll.elapsed().as_millis() < 50 {
            return None;
        }
        self.last_poll = Instant::now();

        let content = fs::read_to_string(&self.state_path).ok()?;
        let mut parts = content.split_whitespace();
        let pid: u32 = parts.next()?.parse().ok()?;
        let token: u128 = parts.next()?.parse().ok()?;
        let wx: f64 = parts.next()?.parse().ok()?;
        let wy: f64 = parts.next()?.parse().ok()?;
        let wz: f64 = parts.next()?.parse().ok()?;
        let vol_idx: usize = parts.next()?.parse().ok()?;
        let dim5_idx: usize = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);

        if pid == self.pid || token <= self.last_seen_token {
            return None;
        }
        self.last_seen_token = token;
        Some(YokeState {
            world_mm: [wx, wy, wz],
            vol_idx,
            dim5_idx,
        })
    }

    pub fn sync_token(&mut self) {
        if let Ok(content) = fs::read_to_string(&self.state_path) {
            let mut parts = content.split_whitespace();
            let _pid = parts.next();
            if let Some(tok_str) = parts.next() {
                if let Ok(tok) = tok_str.parse::<u128>() {
                    self.last_seen_token = tok;
                }
            }
        }
    }
}
