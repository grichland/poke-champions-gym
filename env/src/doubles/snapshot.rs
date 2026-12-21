//! Save, fork and restore for `DoublesEnv`, after `BatchEnv::save` / `restore` (Python: `snapshot`,
//! `fork`, `restore`): a game at its pending decision (any kind, team preview and a seat's
//! half-made choice between its left and right position included) copied out of its slot and put
//! back into a slot of the same or another environment with the same settings and teams. A save
//! carries the State, the outcome source's position, both seats' views, the pending decision with
//! its mask and the side's choices so far, the step count, the decision id and the rows of the last
//! step (per-seat mode: both open views too) and whether the game has ended (a game kept after its
//! end restores as ended). Not carried: the environment's counters (`DCounters`), the slot's
//! episode number and index (a restored game ends under the slot's own episode, then the slot
//! restarts as usual).
//!
//! Built-in players are seeded by slot and decision id, so a save restored into the same slot index
//! with its own source plays on exactly as the original game; in another slot only the players'
//! draws differ.
//!
//! Per-seat mode: a save also carries the episode the game was drawn as and its count of asked
//! decisions, and restores only into a per-seat environment (and a per-position save only into a
//! per-position one). The target slot's game must not have been acted on since it started.

use super::{layout, DPending, DoublesEnv, Team, TeamPool, N_ACTIONS, N_PAIRS};
use cg_engine::sim::doubles::{DSideOptions, PosChoice};
use cg_engine::sim::outcome::Seeded;
use cg_engine::sim::state::{State, MAX_ACTIVE, SIDES};
use cg_engine::sim::Row;
use players::doubles::view::DView;
use std::sync::Arc;

/// The settings a slot's play depends on: a save restores only into an environment with the same
/// ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settings {
    max_steps: u32,
    stop_on_unimplemented: bool,
}

/// A game of a `DoublesEnv` at its pending decision (`DoublesEnv::save` / `fork`), to be put back
/// into a slot with `DoublesEnv::restore`.
#[derive(Clone, Debug)]
pub struct DSlotSave {
    state: State,
    rng: Seeded,
    /// the source a fork drew its luck from (None: the original game's own source)
    pub seed: Option<u64>,
    in_preview: bool,
    rosters: [Team; 2],
    /// the pool indices of the two teams
    pub team_ids: [usize; 2],
    picks: [Option<[u8; 4]>; SIDES],
    episode_seed: u64,
    steps: u32,
    pending: DPending,
    opts: [DSideOptions; SIDES],
    truth: [DSideOptions; SIDES],
    chosen: [[Option<PosChoice>; MAX_ACTIVE]; SIDES],
    mask: [bool; N_ACTIONS],
    views: [DView; SIDES],
    open_views: Option<Box<[DView; SIDES]>>,
    decision: u64,
    rows: Vec<Row>,
    unimpl_seen: u32,
    ended: bool,
    settings: Settings,
    pool: Arc<TeamPool>,
    seat_mode: Option<[&'static str; 2]>,
    draw_episode: u64,
    asked_in_game: u64,
}

impl DSlotSave {
    /// The decision the save waits on.
    pub fn pending(&self) -> DPending {
        self.pending
    }
    /// The saved State.
    pub fn state(&self) -> &State {
        &self.state
    }
    /// A seat's view.
    pub fn view(&self, seat: usize) -> &DView {
        &self.views[seat]
    }
    /// Per-seat mode: a seat's open view.
    pub fn open_view(&self, seat: usize) -> Option<&DView> {
        self.open_views.as_ref().map(|v| &v[seat])
    }
    /// The pending decision's mask (per-position mode).
    pub fn mask(&self) -> &[bool; N_ACTIONS] {
        &self.mask
    }
    /// The pending decision's id (per game, carried by a restore).
    pub fn decision(&self) -> u64 {
        self.decision
    }
    /// Whether the game waits at team preview.
    pub fn in_preview(&self) -> bool {
        self.in_preview
    }
    /// Steps played in the game.
    pub fn steps(&self) -> u32 {
        self.steps
    }
    /// The choices the pending seat made so far this step (left, right).
    pub fn chosen(&self, seat: usize) -> [Option<PosChoice>; MAX_ACTIVE] {
        self.chosen[seat]
    }
    /// The game had ended (a slot kept after its end).
    pub fn ended(&self) -> bool {
        self.ended
    }
    /// Saved from a per-seat environment.
    pub fn per_seat(&self) -> bool {
        self.seat_mode.is_some()
    }
    /// The pending seat's pair mask (from the saved true options).
    pub fn pair_mask(&self) -> [bool; N_PAIRS] {
        layout::pair_mask(&self.truth[self.pending.seat as usize])
    }
    /// Per-seat mode: the episode the game was drawn as (built-in players' seeds use it).
    pub fn draw_episode(&self) -> u64 {
        self.draw_episode
    }

    /// A copy with its own luck from `seed` on (at team preview: the start's draws too).
    pub fn fork(&self, seed: u64) -> DSlotSave {
        let mut x = self.clone();
        x.reseed(seed);
        x
    }

    fn reseed(&mut self, seed: u64) {
        self.rng = Seeded::new(seed);
        if self.in_preview {
            // the start draws from the episode seed (`DSlot::start`)
            self.episode_seed = seed;
        }
        self.seed = Some(seed);
    }
}

impl DoublesEnv {
    fn settings(&self) -> Settings {
        Settings { max_steps: self.cfg.max_steps, stop_on_unimplemented: self.cfg.stop_on_unimplemented }
    }

    /// An exact copy of game `g` at its pending decision: restored with its own source it plays on
    /// as `g` would.
    pub fn save(&self, g: usize) -> DSlotSave {
        let s = &self.slots[g];
        DSlotSave {
            state: s.state,
            rng: s.rng.clone(),
            seed: None,
            in_preview: s.in_preview,
            rosters: s.rosters,
            team_ids: s.team_ids,
            picks: s.picks,
            episode_seed: s.episode_seed,
            steps: s.steps,
            pending: s.pending,
            opts: s.opts,
            truth: s.truth,
            chosen: s.chosen,
            mask: s.mask,
            views: s.views,
            open_views: s.open_views.clone(),
            decision: s.decision,
            rows: s.rows.clone(),
            unimpl_seen: s.unimpl_seen,
            ended: s.ended,
            settings: self.settings(),
            pool: self.pool.clone(),
            seat_mode: s.seat_mode,
            draw_episode: s.draw_episode,
            asked_in_game: s.asked_in_game,
        }
    }

    /// A copy of game `g` with its own luck from `seed` on: the same position, an independent
    /// continuation.
    pub fn fork(&self, g: usize, seed: u64) -> DSlotSave {
        let mut x = self.save(g);
        x.reseed(seed);
        x
    }

    /// Puts a saved game into slot `g`, waiting on the save's pending decision. `seed`: None keeps
    /// the save's own source (a snapshot plays on as the original game; a fork as forked), a seed
    /// draws all luck from then on from it alone. The decision id, step count and team ids come
    /// with it; the slot's episode number does not change and the game ends as any other (its
    /// result counted once), then the slot restarts as usual. Only into a slot whose game has not
    /// started (team preview with no picks given: a game just ended, or a new environment), of an
    /// environment with the same settings (`max_steps`, `stop_on_unimplemented`) and teams. In
    /// per-seat mode (a save of either mode restores only into an environment of its own mode):
    /// into a slot whose current game has not been acted on since it started; the restored game
    /// counts as acted on.
    pub fn restore(&mut self, g: usize, save: &DSlotSave, seed: Option<u64>) -> Result<(), String> {
        if g >= self.slots.len() {
            return Err(format!("restore: game {} of {}", g, self.slots.len()));
        }
        let mine = self.settings();
        if save.settings != mine {
            return Err(format!("restore: the save comes from an environment with other settings ({:?}; this one {:?})", save.settings, mine));
        }
        let mode = |p: bool| if p { "per-seat" } else { "per-position" };
        if save.per_seat() != self.per_seat() {
            return Err(format!("restore: the save comes from an environment with other settings ({}; this one {})", mode(save.per_seat()), mode(self.per_seat())));
        }
        if !Arc::ptr_eq(&save.pool, &self.pool) && save.pool.teams != self.pool.teams {
            return Err("restore: the save comes from an environment with other teams".into());
        }
        let s = &mut self.slots[g];
        if s.per_seat() {
            if !s.fresh {
                return Err(format!("restore: game {} is being played (acted on or restored into since it started, at turn {}); restore into a slot whose game just started, before acting on it", g, s.state.turn));
            }
        } else if !s.in_preview || s.picks.iter().any(|p| p.is_some()) {
            let at = if s.in_preview { "in team preview with picks given".to_string() } else { format!("at turn {}", s.state.turn) };
            return Err(format!("restore: game {} is being played ({}); restore into a slot whose game just ended, before acting on it", g, at));
        }
        let mut x = save.clone();
        if let Some(seed) = seed {
            x.reseed(seed);
        }
        s.state = x.state;
        s.rng = x.rng;
        s.in_preview = x.in_preview;
        s.rosters = x.rosters;
        s.team_ids = x.team_ids;
        s.picks = x.picks;
        s.episode_seed = x.episode_seed;
        s.steps = x.steps;
        s.pending = x.pending;
        s.opts = x.opts;
        s.truth = x.truth;
        s.chosen = x.chosen;
        s.mask = x.mask;
        s.views = x.views;
        s.open_views = x.open_views;
        s.decision = x.decision;
        s.rows = x.rows;
        s.act_rows.clear();
        s.act_steps = 0;
        s.unimpl_seen = x.unimpl_seen;
        s.draw_episode = x.draw_episode;
        s.asked_in_game = x.asked_in_game;
        s.fresh = false;
        s.ended = x.ended;
        Ok(())
    }
}
