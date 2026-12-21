//! Rule masks for `lookahead`: our actions closed at a turn request because of what our side has
//! just done or because they do nothing. They read the player's own Battle only (the runs from
//! `battle::track`) and keep nothing, so one player serves many games and a Battle rebuilt from its
//! messages gives the same mask. The rules, in the order they apply:
//!
//! - `nonull`: damaging moves that do nothing to their active: the damage estimate's highest roll
//!   is 0 (type chart, shown ability, known item; `players::estimate` on the Battle's view of both
//!   actives) other than Counter, Mirror Coat, Metal Burst and Comeuppance; a Ground move into
//!   Levitate (shown, or its form's only ability; not against our Mold Breaker, Teravolt,
//!   Turboblaze), a shown Air Balloon or Magnet Rise, unless Smack Down or Gravity holds it down; a
//!   move of positive priority (its own, not Prankster's) into Psychic Terrain on a grounded foe.
//! - `nofailstatus`: status moves that cannot land on their active: paralysis into Electric or
//!   Limber, Thunder Wave into Ground, a burn into Fire or Water Veil, poison into Steel or Poison
//!   (unless our Corrosion) or Immunity, sleep or Yawn into Insomnia, Vital Spirit or Electric
//!   Terrain, powders and Leech Seed into Grass, powders into Overcoat, Leech Seed or Yawn already
//!   on it; any of these into a Pokemon already statused, Purifying Salt, Comatose, Misty Terrain
//!   or their Safeguard (unless our Infiltrator); these and Leech Seed into a Substitute (not Sing,
//!   a sound move; unless our Infiltrator); a status move aimed at the foe into Good as Gold or,
//!   from our Prankster, into a Dark type. Ability immunities count when shown or the form's only
//!   ability, and not against our Mold Breaker, Teravolt or Turboblaze.
//! - `noredundant`: hazards on their side at their maximum (Stealth Rock, Sticky Web: up; Spikes 3
//!   layers; Toxic Spikes 2), a weather move whose weather is up or while a strong weather is up, a
//!   terrain move whose terrain is up.
//! - `nowasted`: setup moves whose every raised stat is at +6, Belly Drum at half HP or less,
//!   recovery moves (Recover, Roost, Slack Off, Soft-Boiled, Milk Drink, Moonlight, Morning Sun,
//!   Synthesis, Life Dew, Swallow, Rest) at full HP, Substitute behind a Substitute or at a quarter
//!   HP or less.
//! - `nodoubleprotect`: Protect, Detect, King's Shield, Spiky Shield and Baneful Bunker when the
//!   same Pokemon used one of them last turn (the last turn's record).
//! - `noboostko`: setup moves (`track::is_setup`) while their active's best shown move, at the
//!   fixed roll times its accuracy and hits, takes our current HP or more; setup that raises only
//!   Defense, Sp. Def or evasion stays open. A move that fails against a status move
//!   (`movefx::fails_into_status`: Sucker Punch, Upper Hand, Counter, Mirror Coat, Metal Burst,
//!   Comeuppance) is no KO line here: setup moves are status moves.
//! - `maxboosts` N / `maxheals` N: the same Pokemon used setup moves / recovery moves
//!   (`track::is_recovery`: a status move that heals or drains) N turns in a row: those moves are
//!   closed.
//! - `maxsame` N: the same Pokemon used the same move N turns in a row against the same opposing
//!   active: that move is closed while another move stays open. A KO, a switch or a drag on their
//!   side (their active is no longer the run's target) ends the run.
//! - `maxswitches` N: our active left the field by our own choice or effect N turns in a row:
//!   switching is closed while a move stays open. Counted (`battle::track::SideTrack::leave_run`):
//!   a switch by choice; a move that switched the user out (any move with `self_switch` that took
//!   it out; in Reg M-D U-turn, Volt Switch, Flip Turn, Parting Shot, Chilly Reception, Shed Tail,
//!   Baton Pass; Teleport is not in the dex, and Revival Blessing never takes its user out);
//!   Emergency Exit and Wimp Out; Eject Button and Eject Pack. Not counted and not ending a run: a
//!   faint's replacement. Not counted and ending a run: a drag (Roar, Whirlwind, Dragon Tail,
//!   Circle Throw, Red Card), a turn the active stays in and acts or cannot act.
//! - `mirrors` SPECIES: our active and theirs have the same form (a Transform not followed) and it
//!   is listed: our status moves.
//!
//! Shared: only turn requests are masked; a replacement after a faint is no choice and neither
//! counts nor ends a run (the runs are counted from the turns' records: a move by a Pokemon counts,
//! a switch by choice ends them, a turn our side did not act in leaves them); a rule closes its
//! actions only while another action stays open (`maxsame`: another move), so the mask is never all
//! closed; a move and its Mega copy close together. An action is reported with the first rule that
//! closed it.

use battle::{legal, Act, Battle, ReqKind, Side, Who, N_ACTIONS};
use cg_engine::sim::data::*;
use players::estimate::estimate;
use players::max_damage::own_moves;
use players::view::{Fighter, FieldView};
use std::sync::OnceLock;

/// A rule, in the order they apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// `nonull`
    NullMove,
    /// `nofailstatus`
    FailingStatus,
    /// `noredundant`
    RedundantField,
    /// `nowasted`
    WastedSelf,
    /// `nodoubleprotect`
    DoubleProtect,
    /// `noboostko`
    BoostKo,
    /// `maxboosts`
    Boosts,
    /// `maxheals`
    Heals,
    /// `maxsame`
    SameMove,
    /// `maxswitches`
    Switches,
    /// `mirrors`
    Mirror,
}

/// Each rule's name (in `Rule` order), as the search notes give it.
pub const NAMES: [&str; 11] = ["null_move", "failing_status", "redundant_field", "wasted_self", "double_protect", "boost_ko", "boosts", "heals", "same_move", "switches", "mirror"];
/// Each rule's count in a player's rule counts (`fired`), in `Rule` order.
pub const FIRED: &[&str] = &["mask_null_move", "mask_failing_status", "mask_redundant_field", "mask_wasted_self", "mask_double_protect", "mask_boost_ko", "mask_boosts", "mask_heals", "mask_same_move", "mask_switches", "mask_mirror"];

impl Rule {
    /// The rule's name in the search notes (`NAMES`).
    pub fn name(self) -> &'static str {
        NAMES[self as usize]
    }
}

/// The rule set: run limits (0: none), the on/off rules and the mirror species. The default is all
/// off.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rules {
    /// `maxsame` N (0: no limit)
    pub max_same: u8,
    /// `maxswitches` N (0: no limit)
    pub max_switches: u8,
    /// `maxboosts` N (0: no limit)
    pub max_boosts: u8,
    /// `maxheals` N (0: no limit)
    pub max_heals: u8,
    /// `nonull`
    pub null: bool,
    /// `noboostko`
    pub boost_ko: bool,
    /// `nofailstatus`
    pub fail_status: bool,
    /// `noredundant`
    pub redundant: bool,
    /// `nodoubleprotect`
    pub double_protect: bool,
    /// `nowasted`
    pub wasted: bool,
    /// `mirrors`: the species listed
    pub mirrors: Vec<SpeciesId>,
}

/// The option keys `Rules::from_options` reads.
pub const KEYS: [&str; 12] = ["rules", "maxsame", "maxswitches", "maxboosts", "maxheals", "nonull", "noboostko", "nofailstatus", "noredundant", "nodoubleprotect", "nowasted", "mirrors"];
/// The options, for an error message.
pub const OPTIONS: &str = "rules 0|1, maxsame/maxswitches/maxboosts/maxheals 0..255 (0: no limit), nonull/noboostko/nofailstatus/noredundant/nodoubleprotect/nowasted 0|1, mirrors=SPECIES[+SPECIES...]";

impl Rules {
    /// `rules=1`: every rule, limits 3, mirrors of Primarina.
    pub fn all() -> Rules {
        Rules {
            max_same: 3,
            max_switches: 3,
            max_boosts: 3,
            max_heals: 3,
            null: true,
            boost_ko: true,
            fail_status: true,
            redundant: true,
            double_protect: true,
            wasted: true,
            mirrors: vec![SpeciesId::from_id("primarina").expect("primarina")],
        }
    }

    /// Whether every rule is off.
    pub fn is_off(&self) -> bool {
        *self == Rules::default()
    }

    /// The rules from `key=value` options (keys of `KEYS`): `rules=1` first sets every rule, then
    /// each other key overrides its own rule whatever the order. A bad value or an unknown species
    /// is refused.
    pub fn from_options(opts: &[(&str, &str)]) -> Result<Rules, String> {
        let mut r = Rules::default();
        for (k, v) in opts {
            if *k == "rules" && flag(k, v)? {
                r = Rules::all();
            }
        }
        for &(k, v) in opts {
            let limit = || v.parse::<u8>().map_err(|_| format!("lookahead option {}={}: need a whole number 0..255 (0: no limit)", k, v));
            match k {
                "rules" => {}
                "maxsame" => r.max_same = limit()?,
                "maxswitches" => r.max_switches = limit()?,
                "maxboosts" => r.max_boosts = limit()?,
                "maxheals" => r.max_heals = limit()?,
                "nonull" => r.null = flag(k, v)?,
                "noboostko" => r.boost_ko = flag(k, v)?,
                "nofailstatus" => r.fail_status = flag(k, v)?,
                "noredundant" => r.redundant = flag(k, v)?,
                "nodoubleprotect" => r.double_protect = flag(k, v)?,
                "nowasted" => r.wasted = flag(k, v)?,
                "mirrors" => {
                    let mut list = Vec::new();
                    for s in v.split('+').map(str::trim) {
                        let sp = SpeciesId::from_id(s).filter(|x| x.0 != 0).ok_or_else(|| format!("lookahead option mirrors: unknown species {:?}", s))?;
                        if !list.contains(&sp) {
                            list.push(sp);
                        }
                    }
                    r.mirrors = list;
                }
                _ => return Err(format!("no rule option {:?} ({})", k, OPTIONS)),
            }
        }
        Ok(r)
    }
}

fn flag(k: &str, v: &str) -> Result<bool, String> {
    match v {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(format!("lookahead option {}={}: need 0 or 1", k, v)),
    }
}

/// Move tables by id, built once from the move names.
struct Tables {
    /// what a status move inflicts (Kind)
    status: Vec<u8>,
    powder: Vec<bool>,
    /// status moves aimed at the foe (Good as Gold, Prankster into Dark); Curse left out
    foe: Vec<bool>,
    reactive: Vec<bool>,
    /// 1 + the hazard / weather / terrain index
    hazard: Vec<u8>,
    weather: Vec<u8>,
    terrain: Vec<u8>,
    protect: Vec<bool>,
    recover: Vec<bool>,
    /// the stats a setup move raises: atk def spa spd spe accuracy evasion
    raises: Vec<[bool; 7]>,
}

const PAR: u8 = 1;
const SLP: u8 = 2;
const PSN: u8 = 3;
const TOX: u8 = 4;
const BRN: u8 = 5;
const DROWSY: u8 = 6;

const FOE_STATUS: &[&str] = &[
    "afteryou", "attract", "babydolleyes", "block", "charm", "confuseray", "corrosivegas", "cottonspore", "decorate", "defog", "disable", "eerieimpulse", "electrify",
    "encore", "entrainment", "faketears", "featherdance", "flatter", "forestscurse", "gastroacid", "glare", "guardsplit", "guardswap", "healpulse", "hypnosis",
    "instruct", "leechseed", "lockon", "magicpowder", "meanlook", "memento", "metalsound", "nobleroar", "octolock", "painsplit", "partingshot", "poisonpowder",
    "powersplit", "powerswap", "psychup", "quash", "reflecttype", "roar", "roleplay", "scaryface", "screech", "simplebeam", "sing", "skillswap", "sleeppowder",
    "soak", "speedswap", "spicyextract", "spite", "spore", "strengthsap", "stringshot", "stunspore", "swagger", "sweetkiss", "sweetscent", "switcheroo", "taunt",
    "tearfullook", "teeterdance", "thunderwave", "tickle", "topsyturvy", "torment", "toxic", "toxicthread", "transform", "trick", "trickortreat", "whirlwind",
    "willowisp", "worryseed", "yawn",
];

const SETUP_BOOSTS: &[(&str, &str)] = &[
    ("acidarmor", "def"), ("agility", "spe"), ("amnesia", "spd"), ("bulkup", "atk def"), ("calmmind", "spa spd"), ("clangoroussoul", "atk def spa spd spe"),
    ("coil", "atk def accuracy"), ("cosmicpower", "def spd"), ("cottonguard", "def"), ("doubleteam", "evasion"), ("dragondance", "atk spe"), ("growth", "atk spa"),
    ("howl", "atk"), ("irondefense", "def"), ("minimize", "evasion"), ("nastyplot", "spa"), ("noretreat", "atk def spa spd spe"), ("quiverdance", "spa spd spe"),
    ("rockpolish", "spe"), ("shellsmash", "atk spa spe"), ("shelter", "def"), ("shiftgear", "atk spe"), ("swordsdance", "atk"), ("bellydrum", "atk"),
];
const STATS: [&str; 7] = ["atk", "def", "spa", "spd", "spe", "accuracy", "evasion"];

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let n = MOVES.len();
        let mut t = Tables {
            status: vec![0; n],
            powder: vec![false; n],
            foe: vec![false; n],
            reactive: vec![false; n],
            hazard: vec![0; n],
            weather: vec![0; n],
            terrain: vec![0; n],
            protect: vec![false; n],
            recover: vec![false; n],
            raises: vec![[false; 7]; n],
        };
        let ids = |names: &[&str]| -> Vec<usize> { names.iter().filter_map(|s| MoveId::from_id(s)).map(|m| m.0 as usize).collect() };
        for (names, kind) in [(&["thunderwave", "glare", "stunspore"][..], PAR), (&["sleeppowder", "spore", "hypnosis", "sing"], SLP), (&["poisonpowder"], PSN), (&["toxic"], TOX), (&["willowisp"], BRN), (&["yawn"], DROWSY)] {
            for i in ids(names) {
                t.status[i] = kind;
            }
        }
        let set = |v: &mut Vec<bool>, names: &[&str]| ids(names).into_iter().for_each(|i| v[i] = true);
        set(&mut t.powder, &["sleeppowder", "spore", "stunspore", "poisonpowder"]);
        set(&mut t.foe, FOE_STATUS);
        set(&mut t.reactive, &["counter", "mirrorcoat", "metalburst", "comeuppance"]);
        set(&mut t.protect, &["protect", "detect", "kingsshield", "spikyshield", "banefulbunker"]);
        set(&mut t.recover, &["recover", "roost", "slackoff", "softboiled", "milkdrink", "moonlight", "morningsun", "synthesis", "lifedew", "swallow", "rest"]);
        for (v, names) in [(&mut t.hazard, ["stealthrock", "spikes", "toxicspikes", "stickyweb"]), (&mut t.weather, ["sunnyday", "raindance", "sandstorm", "snowscape"]), (&mut t.terrain, ["electricterrain", "grassyterrain", "mistyterrain", "psychicterrain"])] {
            for (k, name) in names.iter().enumerate() {
                if let Some(m) = MoveId::from_id(name) {
                    v[m.0 as usize] = k as u8 + 1;
                }
            }
        }
        for (name, stats) in SETUP_BOOSTS {
            if let Some(m) = MoveId::from_id(name) {
                for s in stats.split(' ') {
                    t.raises[m.0 as usize][STATS.iter().position(|x| x == &s).expect("stat")] = true;
                }
            }
        }
        t
    })
}

/// Every move name the rules use is a move of the data (a test checks it).
pub fn unknown_moves() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = FOE_STATUS.to_vec();
    all.extend(SETUP_BOOSTS.iter().map(|x| x.0));
    all.extend([
        "thunderwave", "glare", "stunspore", "sleeppowder", "spore", "hypnosis", "sing", "poisonpowder", "toxic", "willowisp", "yawn", "leechseed", "counter", "mirrorcoat",
        "metalburst", "comeuppance", "protect", "detect", "kingsshield", "spikyshield", "banefulbunker", "recover", "roost", "slackoff", "softboiled", "milkdrink",
        "moonlight", "morningsun", "synthesis", "lifedew", "swallow", "rest", "stealthrock", "spikes", "toxicspikes", "stickyweb", "sunnyday", "raindance", "sandstorm",
        "snowscape", "electricterrain", "grassyterrain", "mistyterrain", "psychicterrain", "substitute", "bellydrum",
    ]);
    all.into_iter().filter(|s| MoveId::from_id(s).is_none()).collect()
}

fn has_vol(b: &Battle, s: Side, id: &str) -> bool {
    b.side(s).active.vols.iter().flatten().any(|v| v.cond.id() == id)
}

/// The form a Pokemon on the field shows: the one it transformed into, else its form, species or
/// preview.
fn shown_form(b: &Battle, w: Who) -> Option<SpeciesId> {
    let a = &b.side(w.side).active;
    if a.slot == Some(w.slot) && !a.out {
        if let Some(t) = a.transformed {
            return Some(t);
        }
    }
    let m = b.mon(w);
    m.form.or(m.species).or(m.preview)
}

/// The moves of a Pokemon on the field: its copied moves while transformed, else its own (theirs:
/// shown).
fn field_moves(b: &Battle, w: Who) -> [Option<MoveId>; 4] {
    let a = &b.side(w.side).active;
    if a.slot == Some(w.slot) && !a.out && a.transformed.is_some() {
        a.t_moves
    } else {
        b.mon(w).moves
    }
}

/// The mask being built: open actions and what closed the others.
struct Mask {
    open: [bool; N_ACTIONS],
    closed: Vec<(usize, Rule)>,
}

impl Mask {
    /// Closes the open copies of move slots `bad`, unless that leaves no action open (`moves_only`:
    /// no move open).
    fn close_slots(&mut self, bad: [bool; 4], rule: Rule, moves_only: bool) {
        let mut shut = [false; N_ACTIONS];
        for j in 0..4 {
            if bad[j] {
                shut[j] = self.open[j];
                shut[j + 4] = self.open[j + 4];
            }
        }
        let rest = if moves_only { 0..8 } else { 0..N_ACTIONS };
        if !shut.iter().any(|x| *x) || !rest.clone().any(|a| self.open[a] && !shut[a]) {
            return;
        }
        for a in 0..N_ACTIONS {
            if shut[a] {
                self.open[a] = false;
                self.closed.push((a, rule));
            }
        }
    }
}

/// Our actions closed at a request of `kind` of `b` with the rule that closed each, in the order
/// closed; empty when the rules are off, at a replace request, or when no action is closed.
pub fn closed(rules: &Rules, b: &Battle, kind: ReqKind) -> Vec<(usize, Rule)> {
    if rules.is_off() || kind != ReqKind::Turn {
        return Vec::new();
    }
    let l = legal(b, kind);
    let Some(me) = b.active(Side::Own) else { return Vec::new() };
    if l.forced.is_some() || l.count() < 2 {
        return Vec::new();
    }
    let mut m = Mask { open: l.mask, closed: Vec::new() };
    let t = tables();
    let moves = own_moves(b, me);
    let mid = |j: usize| moves[j].filter(|x| !x.is_none());
    let per_slot = |f: &dyn Fn(MoveId) -> bool| -> [bool; 4] { std::array::from_fn(|j| mid(j).map_or(false, f)) };
    let ours = b.mon(me);
    let hp = ours.hp / 100.0;
    let our_ab = ours.ability.map_or("", |a| a.id());
    let breaker = matches!(our_ab, "moldbreaker" | "teravolt" | "turboblaze");
    let foe = b.active(Side::Opp).filter(|w| !b.mon(*w).fainted);
    let field = FieldView::of(b);
    let gravity = b.field.rooms[battle::R_GRAVITY].is_some();
    let terrain = b.field.terrain.map_or("", |x| x.cond.id());
    let category = |mv: MoveId| mv.data().category;

    // their active as the rules read it
    struct Foe {
        types: [Type; 2],
        airborne: bool,
        grounded: bool,
        statused: bool,
        their: Box<dyn Fn(&str) -> bool>,
        fighter: Fighter,
        w: Who,
    }
    let foe_info = foe.map(|w| {
        let fm = b.mon(w);
        let known = fm.ability;
        let mut possible: Vec<AbilityId> = Vec::new();
        if let Some(f) = shown_form(b, w) {
            for ab in f.data().abilities {
                if ab.0 != 0 && possible.len() < 3 && !possible.contains(&ab) {
                    possible.push(ab);
                }
            }
        }
        // shown, or the only ability its form can have
        let their = move |x: &str| match known {
            Some(a) => a.id() == x,
            None => possible.len() == 1 && possible[0].id() == x,
        };
        let types = b.types(w).or(shown_form(b, w).map(|f| f.data().types)).unwrap_or([Type::Typeless; 2]);
        let balloon = matches!(fm.item, battle::ItemState::Held(i) if i.id() == "airballoon");
        let smacked = has_vol(b, Side::Opp, "smackdown");
        let airborne = ((their("levitate") && !breaker) || balloon || has_vol(b, Side::Opp, "magnetrise")) && !(smacked || gravity);
        let grounded = !airborne && (!types.contains(&Type::Flying) || gravity || smacked);
        Foe { types, airborne, grounded, statused: fm.status != Status::None, their: Box::new(their), fighter: Fighter::of(b, w, false), w }
    });
    let me_f = Fighter::of(b, me, false);

    if rules.null {
        if let Some(f) = &foe_info {
            let bad = per_slot(&|mv| {
                let d = mv.data();
                if d.category == Category::Status {
                    return false;
                }
                let zero = estimate(&field, &me_f, mv, &f.fighter, Some(b)).max_frac() <= 0.0 && !t.reactive[mv.0 as usize];
                zero || (d.ty == Type::Ground && f.airborne) || (d.priority > 0 && terrain == "psychicterrain" && f.grounded)
            });
            m.close_slots(bad, Rule::NullMove, false);
        }
    }
    if rules.fail_status {
        if let Some(f) = &foe_info {
            let their = &f.their;
            let ty = |x: Type| f.types.contains(&x);
            let ab = |x: &str| their(x) && !breaker;
            let infiltrate = our_ab == "infiltrator";
            let no_status = f.statused
                || ((their("purifyingsalt") || their("comatose")) && !breaker)
                || (terrain == "mistyterrain" && f.grounded)
                || (b.sides[1].conds[4].is_some() && !infiltrate);
            let sub = has_vol(b, Side::Opp, "substitute") && !infiltrate;
            let bad = per_slot(&|mv| {
                if category(mv) != Category::Status {
                    return false;
                }
                let i = mv.0 as usize;
                let (kind, id) = (t.status[i], mv.id());
                let seed = id == "leechseed";
                let poison = kind == PSN || kind == TOX;
                let sleep = kind == SLP || kind == DROWSY;
                (kind == PAR && (ty(Type::Electric) || ab("limber")))
                    || (id == "thunderwave" && ty(Type::Ground))
                    || (kind == BRN && (ty(Type::Fire) || ab("waterveil")))
                    || (poison && (ty(Type::Steel) || ty(Type::Poison)) && our_ab != "corrosion")
                    || (poison && ab("immunity"))
                    || (sleep && ((ab("insomnia") || ab("vitalspirit")) || (terrain == "electricterrain" && f.grounded)))
                    || ((t.powder[i] || seed) && ty(Type::Grass))
                    || (t.powder[i] && ab("overcoat"))
                    || (seed && has_vol(b, Side::Opp, "leechseed"))
                    || (kind == DROWSY && has_vol(b, Side::Opp, "yawn"))
                    || (kind > 0 && no_status)
                    || ((kind > 0 || seed) && id != "sing" && sub)
                    || (t.foe[i] && ab("goodasgold"))
                    || (t.foe[i] && our_ab == "prankster" && ty(Type::Dark))
            });
            m.close_slots(bad, Rule::FailingStatus, false);
        }
    }
    if rules.redundant {
        let opp = &b.sides[1].conds;
        // SIDE_CONDS: spikes 5, toxicspikes 6, stealthrock 7, stickyweb 8
        let layers = |k: usize| opp[k].map_or(0, |c| c.layers);
        let full = [opp[7].is_some(), layers(5) >= 3, layers(6) >= 2, opp[8].is_some()];
        let weather = b.field.weather.map_or("", |w| w.cond.id());
        let kind = match weather {
            "sunnyday" | "desolateland" => 1,
            "raindance" | "primordialsea" => 2,
            "sandstorm" => 3,
            "snowscape" | "hail" => 4,
            _ => 0,
        };
        let strong = matches!(weather, "desolateland" | "primordialsea" | "deltastream");
        let terr = match terrain {
            "electricterrain" => 1,
            "grassyterrain" => 2,
            "mistyterrain" => 3,
            "psychicterrain" => 4,
            _ => 0,
        };
        let bad = per_slot(&|mv| {
            let i = mv.0 as usize;
            let (h, w, tr) = (t.hazard[i], t.weather[i], t.terrain[i]);
            (h > 0 && full[h as usize - 1]) || (w > 0 && (w == kind || strong)) || (tr > 0 && tr == terr)
        });
        m.close_slots(bad, Rule::RedundantField, false);
    }
    if rules.wasted {
        let boosts = b.side(Side::Own).active.boosts;
        let bad = per_slot(&|mv| {
            let i = mv.0 as usize;
            let r = t.raises[i];
            let topped = r.iter().any(|x| *x) && (0..7).all(|k| !r[k] || boosts[k] >= 6);
            let id = mv.id();
            topped
                || (id == "bellydrum" && hp <= 0.5)
                || (t.recover[i] && hp >= 1.0 - 1e-6)
                || (id == "substitute" && (has_vol(b, Side::Own, "substitute") || hp <= 0.25))
        });
        m.close_slots(bad, Rule::WastedSelf, false);
    }
    if rules.double_protect {
        let r = b.side(Side::Own).last;
        let last = matches!(r.act, Act::Move | Act::Pivot) && r.mon == Some(me.slot) && r.mv.map_or(false, |x| t.protect[x.0 as usize]);
        if last {
            m.close_slots(per_slot(&|mv| t.protect[mv.0 as usize]), Rule::DoubleProtect, false);
        }
    }
    if rules.boost_ko {
        if let Some(f) = &foe_info {
            if hp > 0.0 {
                // setup moves are status moves: Sucker Punch and its like fail against them (no KO
                // line)
                let best = field_moves(b, f.w).iter().flatten().filter(|&&mv| !cg_engine::sim::movefx::fails_into_status(mv)).map(|&mv| estimate(&field, &f.fighter, mv, &me_f, Some(b)).expected() / hp).fold(0.0f32, f32::max);
                if best >= 1.0 {
                    let bad = per_slot(&|mv| {
                        let r = t.raises[mv.0 as usize];
                        // only Defense, Sp. Def or evasion: it may be what stops the KO
                        let defensive = r.iter().any(|x| *x) && (0..7).all(|k| !r[k] || matches!(k, 1 | 3 | 6));
                        battle::track::is_setup(mv) && !defensive
                    });
                    m.close_slots(bad, Rule::BoostKo, false);
                }
            }
        }
    }
    let tr = &b.track.sides[0];
    let mine = tr.run_mon == Some(me.slot);
    if rules.max_boosts > 0 && mine && tr.setup_run >= rules.max_boosts {
        m.close_slots(per_slot(&battle::track::is_setup), Rule::Boosts, false);
    }
    if rules.max_heals > 0 && mine && tr.heal_run >= rules.max_heals {
        m.close_slots(per_slot(&battle::track::is_recovery), Rule::Heals, false);
    }
    // the same move against the same target only: a KO, switch or drag on their side since the
    // run's last move (their active is not the run's target) ends it
    let same_target = tr.run_target == b.sides[1].active.slot;
    if rules.max_same > 0 && mine && same_target && tr.same_run >= rules.max_same {
        if let Some(run) = tr.run_move {
            m.close_slots(per_slot(&|mv| mv == run), Rule::SameMove, true);
        }
    }
    if rules.max_switches > 0 && b.track.sides[0].leave_run >= rules.max_switches && m.open[..8].iter().any(|x| *x) {
        for a in 8..N_ACTIONS {
            if m.open[a] {
                m.open[a] = false;
                m.closed.push((a, Rule::Switches));
            }
        }
    }
    if !rules.mirrors.is_empty() {
        // the form the Pokemon has (a Transform is not followed)
        let form = |w: Who| b.mon(w).form.or(b.mon(w).species).or(b.mon(w).preview);
        if let (Some(w), Some(ours)) = (foe, form(me)) {
            if form(w) == Some(ours) && rules.mirrors.contains(&ours) {
                m.close_slots(per_slot(&|mv| category(mv) == Category::Status), Rule::Mirror, false);
            }
        }
    }
    m.closed
}

/// `closed` as a mask of the actions left open (the legal mask less the closed ones).
pub fn open_mask(rules: &Rules, b: &Battle, kind: ReqKind) -> ([bool; N_ACTIONS], Vec<(usize, Rule)>) {
    let mut open = legal(b, kind).mask;
    let c = closed(rules, b, kind);
    for (a, _) in &c {
        open[*a] = false;
    }
    (open, c)
}
