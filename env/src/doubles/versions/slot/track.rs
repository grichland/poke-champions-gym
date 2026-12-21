//! The finished replays of versions, kept for an identical input only: the key is a digest of
//! everything the replay reads but the lines (the battle's key, our seat, both sheets, both picks
//! and mirrors, the ruleset's overrides) and the number of lines read. Any other key is a miss and
//! a full replay; a finished replay is never fed on.
//!
//! The cache is bounded by an estimate of the bytes it holds: the oldest entries go first. A
//! battle's lines only grow, so keeping a replay at a larger line count drops that battle's replays
//! at smaller ones.

use super::{HistEntry, Replayed};
use crate::teams::mix;
use cg_engine::sim::data::Overrides;
use cg_engine::sim::MonSpec;
use cg_engine::sim::Row;
use ingest::build::Fill;
use ingest::follow;
use obs::doubles::open::DOpen;
use std::collections::{HashMap, VecDeque};
use std::mem::size_of;
use std::sync::Arc;

/// Bytes of kept replays (the estimate of `kept_bytes`) before the oldest go.
pub const CACHE_BYTES: usize = 256 << 20;

/// Entries of the two small records (line counts seen, the latest per battle) before each starts
/// again empty.
const LINES_SEEN_MAX: usize = 1 << 16;

/// The digest of one version's replay input, the lines aside.
pub fn digest(key: u64, seat: usize, sheets: [&[MonSpec; 6]; 2], order: &follow::Picks, mirror: [bool; 2], ov: &Overrides) -> u64 {
    let mut h = mix(0x7472_6163_6b00, key);
    h = mix(h, seat as u64);
    for side in 0..2 {
        for b in format!("{:?}", sheets[side]).bytes() {
            h = mix(h, b as u64);
        }
        for &r in &order[side] {
            h = mix(h, r as u64);
        }
        h = mix(h, mirror[side] as u64);
    }
    h = mix(h, ov.max_pp.len() as u64);
    for &(m, pp) in &ov.max_pp {
        h = mix(h, ((m.0 as u64) << 8) | pp as u64);
    }
    h
}

/// The bytes a kept replay holds, estimated from its parts.
pub fn kept_bytes(r: &Replayed) -> usize {
    let hist: usize = r.history.iter().map(|h| size_of::<DOpen>() + h.fills.capacity() * size_of::<Fill>()).sum();
    size_of::<Replayed>() + r.rows.capacity() * size_of::<Row>() + r.fills.capacity() * size_of::<Fill>() + r.history.capacity() * size_of::<HistEntry>() + hist
}

/// Hits, misses, and misses whose line count was held under another digest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheCounts {
    /// lookups that found a replay
    pub hits: u64,
    /// lookups that found none
    pub misses: u64,
    /// of the misses, those whose line count was held under another digest
    pub digest_misses: u64,
}

struct Kept {
    battle: (u64, usize),
    bytes: usize,
    stamp: u64,
    r: Arc<Replayed>,
}

/// The finished replays kept, bounded by `cap` estimated bytes (see the module documentation).
pub struct VersionCache {
    map: HashMap<(u64, usize), Kept>,
    /// (digest, lines, stamp) oldest first; a stamp no longer in the map is passed over
    order: VecDeque<(u64, usize, u64)>,
    /// (battle key, seat, lines) seen with some digest
    lines_seen: HashMap<(u64, usize, usize), u64>,
    /// the largest line count kept per battle
    latest: HashMap<(u64, usize), usize>,
    bytes: usize,
    cap: usize,
    stamp: u64,
    /// hits and misses since creation
    pub counts: CacheCounts,
}

impl Default for VersionCache {
    fn default() -> VersionCache {
        VersionCache::with_cap(CACHE_BYTES)
    }
}

impl VersionCache {
    /// An empty cache of `CACHE_BYTES`.
    pub fn new() -> VersionCache {
        VersionCache::default()
    }

    /// A cache holding at most `cap` bytes (the estimate of `kept_bytes`).
    pub fn with_cap(cap: usize) -> VersionCache {
        VersionCache { map: HashMap::new(), order: VecDeque::new(), lines_seen: HashMap::new(), latest: HashMap::new(), bytes: 0, cap, stamp: 0, counts: CacheCounts::default() }
    }

    /// The number of replays held.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether no replay is held.
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// The bytes held (the estimate of `kept_bytes`).
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// The finished replay held for (`digest`, `lines`), counted as a hit or a miss.
    pub fn get(&mut self, battle: (u64, usize), digest: u64, lines: usize) -> Option<Arc<Replayed>> {
        match self.map.get(&(digest, lines)) {
            Some(k) => {
                self.counts.hits += 1;
                Some(k.r.clone())
            }
            None => {
                self.counts.misses += 1;
                if self.lines_seen.get(&(battle.0, battle.1, lines)).is_some_and(|&d| d != digest) {
                    self.counts.digest_misses += 1;
                }
                None
            }
        }
    }

    /// Keeps a finished replay for (`digest`, `lines`), dropping the battle's replays at fewer
    /// lines and the oldest entries beyond the byte cap.
    pub fn put(&mut self, battle: (u64, usize), digest: u64, lines: usize, r: Arc<Replayed>) {
        if self.latest.len() >= LINES_SEEN_MAX {
            self.latest.clear();
        }
        let latest = self.latest.entry(battle).or_insert(0);
        if lines > *latest {
            let was = *latest;
            *latest = lines;
            if was > 0 {
                self.drop_older(battle, lines);
            }
        }
        if let Some(old) = self.map.remove(&(digest, lines)) {
            self.bytes -= old.bytes;
        }
        let bytes = kept_bytes(&r);
        self.stamp += 1;
        self.map.insert((digest, lines), Kept { battle, bytes, stamp: self.stamp, r });
        self.order.push_back((digest, lines, self.stamp));
        self.bytes += bytes;
        while self.bytes > self.cap {
            let Some((d, l, s)) = self.order.pop_front() else { break };
            if self.map.get(&(d, l)).is_some_and(|k| k.stamp == s) {
                let k = self.map.remove(&(d, l)).expect("kept");
                self.bytes -= k.bytes;
            }
        }
        if self.order.len() > 4 * self.map.len() + 64 {
            let map = &self.map;
            self.order.retain(|&(d, l, s)| map.get(&(d, l)).is_some_and(|k| k.stamp == s));
        }
        if self.lines_seen.len() >= LINES_SEEN_MAX {
            self.lines_seen.clear();
        }
        self.lines_seen.insert((battle.0, battle.1, lines), digest);
    }

    /// Drops the battle's replays kept at fewer lines than `lines`.
    fn drop_older(&mut self, battle: (u64, usize), lines: usize) {
        let mut freed = 0;
        self.map.retain(|&(_, l), k| {
            let keep = k.battle != battle || l >= lines;
            if !keep {
                freed += k.bytes;
            }
            keep
        });
        self.bytes -= freed;
        self.lines_seen.retain(|&(b, s, l), _| (b, s) != battle || l >= lines);
    }
}
