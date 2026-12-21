//! Helpers for building Battles through the builder from event lists.
#![allow(dead_code)]

use battle::*;
use obs::{observe, ObsBuffers};
use cg_engine::sim::calc::stat_from_points;
use cg_engine::sim::data::*;

pub fn stats_of(species: &str, nature: &str, points: [u8; 6]) -> [i32; 6] {
    let d = SpeciesId::from_id(species).unwrap().data();
    let n = nature_from_id(nature).unwrap();
    let st = [Stat::Hp, Stat::Atk, Stat::Def, Stat::Spa, Stat::Spd, Stat::Spe];
    let mut out = [0; 6];
    for i in 0..6 {
        out[i] = stat_from_points(d.base_stats[i], points[i], st[i], n) as i32;
    }
    out
}

pub fn set(species: &str, item: Option<&str>, ability: &str, moves: [&str; 4]) -> SetMsg {
    let points = [2, 32, 0, 0, 0, 32];
    SetMsg {
        species: species.into(),
        item: item.map(|x| x.into()),
        ability: ability.into(),
        moves: moves.iter().map(|m| m.to_string()).collect(),
        nature: Some("jolly".into()),
        points: Some(points.map(|x| x as i32)),
        stats: stats_of(species, "jolly", points),
    }
}

pub fn own(sp: &str) -> Mon {
    Mon::new(Side::Own, sp)
}
pub fn opp(sp: &str) -> Mon {
    Mon::new(Side::Opp, sp)
}

pub fn mv(who: Mon, m: &str) -> Event {
    Event::Move { who, mv: m.into(), priority: None, called_by: None }
}
pub fn enter(who: Mon) -> Event {
    Event::Enter { who, forced: false }
}
pub fn withdraw(who: Mon) -> Event {
    Event::Withdraw { who, pivot: false }
}
pub fn turn(n: u32) -> Event {
    Event::Turn { n }
}
pub fn hp_own(who: &str, before: i32, after: i32) -> Event {
    let dir = if after < before { HpDir::Lost } else { HpDir::Restored };
    Event::Hp { who: own(who), dir, hp: Hp::Own { before, after } }
}
pub fn hp_opp(who: &str, before: f64, after: f64) -> Event {
    let dir = if after < before { HpDir::Lost } else { HpDir::Restored };
    Event::Hp { who: opp(who), dir, hp: Hp::Opp { before_pct: before, after_pct: after } }
}
pub fn vol(who: Mon, effect: &str, detail: Option<Detail>) -> Event {
    Event::Volatile { who, effect: effect.into(), detail }
}
pub fn boost(who: Mon, stat: &str, by: i32) -> Event {
    Event::Boost { who, stats: vec![stat.into()], by }
}
pub fn side_start(side: Side, effect: &str) -> Event {
    Event::SideCond { side, effect: effect.into(), what: SideWhat::Start, mon: None }
}

fn msg(body: Body) -> Message {
    Message { v: CONTRACT_VERSION.into(), battle: "t".into(), body }
}

/// A Battle under construction, from one seat.
pub struct G {
    pub b: Builder,
}

impl G {
    pub fn new(team: Vec<SetMsg>, preview: &[&str]) -> G {
        let mut b = Builder::new();
        let preview = preview.iter().map(|p| if p.is_empty() { None } else { Some(p.to_string()) }).collect();
        b.apply(&Input::Msg(msg(Body::BattleStart { own_team: team, opp_preview: preview })));
        G { b }
    }
    pub fn picks(&mut self, p: [u8; 3]) -> &mut G {
        self.b.apply(&Input::Picks(Picks { picks: p.to_vec() }));
        self
    }
    pub fn ev(&mut self, e: Event) -> &mut G {
        self.b.apply(&Input::Msg(msg(Body::Events { events: vec![e], fallback: None })));
        self
    }
    pub fn evs(&mut self, es: Vec<Event>) -> &mut G {
        for e in es {
            self.ev(e);
        }
        self
    }
    pub fn obs(&self, kind: ReqKind) -> Box<ObsBuffers> {
        let mut o = Box::new(ObsBuffers::default());
        observe(&self.b.battle, kind, &mut o);
        o
    }
    pub fn battle(&self) -> &Battle {
        &self.b.battle
    }
}

/// A fixed six (Gholdengo, Garchomp, Golisopod, Primarina, Mamoswine, Cinderace) and a fixed opposing preview.
pub fn gold() -> Vec<SetMsg> {
    vec![
        set("gholdengo", Some("choicescarf"), "goodasgold", ["makeitrain", "shadowball", "nastyplot", "recover"]),
        set("garchomp", Some("garchompitez"), "roughskin", ["earthquake", "dragonclaw", "swordsdance", "protect"]),
        set("golisopod", None, "emergencyexit", ["uturn", "liquidation", "spikes", "protect"]),
        set("primarina", Some("leftovers"), "torrent", ["moonblast", "hydropump", "wish", "protect"]),
        set("mamoswine", Some("focussash"), "oblivious", ["earthquake", "iceshard", "stealthrock", "iciclecrash"]),
        set("cinderace", Some("lifeorb"), "blaze", ["pyroball", "uturn", "highjumpkick", "suckerpunch"]),
    ]
}

pub const PREVIEW: [&str; 6] = ["rotomwash", "snorlax", "glimmora", "dragonite", "tyranitar", "mamoswine"];

/// Rows of a buffer by feature: value of a row feature at an offset.
pub fn row(o: &ObsBuffers, r: usize, off: usize) -> f32 {
    o.rows[r][off]
}
pub fn slot(o: &ObsBuffers, r: usize, s: usize, off: usize) -> f32 {
    o.rows[r][obs::layout::MOVE_BASE + obs::layout::MOVE_STRIDE * s + off]
}

pub fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

/// A truth for the opponent consistent with what the Battle shows: the seen ones brought, then the first
/// unseen in preview order up to three; each set's species, item, ability and revealed moves as shown, the
/// rest drawn (learnable moves, a nature, points within the limits).
pub fn truth_for(b: &Battle, rng: &mut players::Rng) -> ([cg_engine::sim::MonSpec; 6], [bool; 6]) {
    use cg_engine::sim::MonSpec;
    let team = &b.sides[1].team;
    let mut brought = [false; 6];
    let mut n = 0;
    for seen in [true, false] {
        for i in 0..6 {
            if team[i].seen == seen && n < 3 {
                brought[i] = true;
                n += 1;
            }
        }
    }
    let items = ["leftovers", "choicescarf", "sitrusberry", "lifeorb", "focussash", "choicescarf"];
    let mut sets = [MonSpec::default(); 6];
    for i in 0..6 {
        let m = &team[i];
        let sp = m.species.or(m.preview).unwrap_or_else(|| SpeciesId::from_id("snorlax").unwrap());
        let item = match m.item {
            ItemState::Held(it) | ItemState::Gone(Some(it)) => it,
            ItemState::Gone(None) => ItemId(0),
            ItemState::Unknown if rng.below(5) == 0 => ItemId(0),
            ItemState::Unknown => ItemId::from_id(items[rng.below(items.len())]).unwrap(),
        };
        let ability = m.base_ability.or(m.ability).unwrap_or(sp.data().abilities[0]);
        let mut moves = [MoveId::NONE; 4];
        let mut k = 0;
        for x in m.moves.iter().flatten() {
            moves[k] = *x;
            k += 1;
        }
        let mut tries = 0;
        while k < 4 && tries < 2000 {
            tries += 1;
            let x = MoveId((1 + rng.below(MOVES.len() - 1)) as u16);
            if obs::can_learn(sp, x) && !moves.contains(&x) {
                moves[k] = x;
                k += 1;
            }
        }
        let mut evs = [0u8; 6];
        let mut left = 66i32;
        for j in 0..6 {
            let x = (rng.below(33) as i32).min(left);
            evs[j] = x as u8;
            left -= x;
        }
        sets[i] = MonSpec { species: sp, ability, item, moves, nmoves: k as u8, nature: rng.below(25) as u8, evs, gender: 0 };
    }
    (sets, brought)
}

/// Both fills of one decision: the player's and the oracle's.
pub fn both(b: &Battle, kind: ReqKind, t: &obs::Truth) -> (Box<ObsBuffers>, Box<ObsBuffers>) {
    let mut p = Box::new(ObsBuffers::default());
    let mut o = Box::new(ObsBuffers::default());
    observe(b, kind, &mut p);
    obs::observe_oracle(b, t, kind, &mut o);
    (p, o)
}
