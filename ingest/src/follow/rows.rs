//! Each line's engine rows and its change to the record. Rows are given for the kinds a doubles view reads
//! (and `Withdraw`, `Faint`, `Revive`, `End`); a line that writes none of them changes only the record.

use super::*;

/// A cause named by a `[from]` tag.
pub(super) fn fx_named(f: &str, cur: Option<MoveId>) -> Fx {
    if let Some(x) = f.strip_prefix("item: ") {
        return item_named(x).map_or(Fx::None, Fx::Item);
    }
    if let Some(x) = f.strip_prefix("ability: ") {
        return ability_named(x).map_or(Fx::None, Fx::Ability);
    }
    if f.starts_with("move: ") {
        return move_named(f).map_or_else(|| cond_named(f).map_or(Fx::None, Fx::Cond), Fx::Move);
    }
    match f {
        "Recoil" => return Fx::Recoil(cur.unwrap_or(MoveId::NONE)),
        "recoil" => return Fx::Recoil(moves::STRUGGLE),
        "drain" => return Fx::Drain(cur.unwrap_or(MoveId::NONE)),
        "confusion" => return Fx::Confusion,
        _ => {}
    }
    if let Some(st) = status_from_word(f) {
        return Fx::Status(st);
    }
    if let Some(c) = cond_named(f) {
        return match cg_engine::sim::log::status_of(c) {
            Some(st) => Fx::Status(st),
            None => Fx::Cond(c),
        };
    }
    move_named(f).map_or(Fx::None, Fx::Cost)
}

/// A `cant` reason naming an ability that stops a foe's priority move: the line names the holder.
fn blocks_others(reason: &str) -> bool {
    matches!(reason.strip_prefix("ability: "), Some("Armor Tail" | "Dazzling" | "Queenly Majesty"))
}

/// The condition a `cant` line's reason names.
fn cant_why(reason: &str) -> Fx {
    if let Some(st) = status_from_word(reason) {
        return Fx::Status(st);
    }
    match reason {
        "nopp" => Fx::None,
        "recharge" => Fx::Cond(conds::MUSTRECHARGE),
        "flinch" => Fx::Cond(conds::FLINCH),
        "Disable" => Fx::Cond(conds::DISABLE),
        "Attract" => Fx::Cond(conds::ATTRACT),
        "Focus Punch" => Fx::Move(moves::FOCUSPUNCH),
        r if r.starts_with("ability: ") => ability_named(r).map_or(Fx::None, Fx::Ability),
        r => match cond_named(r) {
            Some(c) => Fx::Cond(c),
            None => move_named(r).map_or(Fx::None, Fx::Move),
        },
    }
}

fn stat_index(s: &str) -> Option<usize> {
    BOOST_IDS.iter().position(|x| *x == s)
}

const PROTECT_PLAIN: [&str; 4] = ["protect", "kingsshield", "obstruct", "silktrap"];
const PROTECT_MOVE: [&str; 3] = ["banefulbunker", "burningbulwark", "spikyshield"];
const HAZARDS: [&str; 4] = ["spikes", "toxicspikes", "stealthrock", "stickyweb"];
/// The protecting moves whose success keeps a stall count (with Wide Guard and Quick Guard).
const STALLING: [Cond; 5] = [conds::PROTECT, conds::KINGSSHIELD, conds::SPIKYSHIELD, conds::BANEFULBUNKER, conds::ENDURE];

impl Follower {
    fn tag_of(&self, tags: &Tags) -> Result<Option<(u8, u8)>, Stop> {
        match tags.of() {
            Some(w) => self.mon_of(&w).map(Some),
            None => Ok(None),
        }
    }

    fn who_opt(&self, m: Option<(u8, u8)>) -> Result<Option<Who>, Stop> {
        m.map(|m| self.who(m)).transpose()
    }

    fn cur_mv(&self) -> Option<MoveId> {
        self.cur.map(|c| c.mv)
    }

    /// An item used by a Pokémon already at 0 HP (the user of Explosion): an ally with Symbiosis takes its
    /// own item and cannot give it, so the item goes back with no order (no line shows it).
    fn symbiosis_back(&mut self, m: (u8, u8)) {
        let gone = self.cur.map_or(false, |c| c.user == m && c.mv.data().selfdestruct == SelfDestruct::Always) || self.rec(m).hp.map_or(false, |h| h.0 == 0);
        let Some(pos) = self.pos_of(m) else { return };
        if !gone {
            return;
        }
        let Some(r) = self.battle.alive_at(m.0 as usize, 1 - pos as usize) else { return };
        let a = (m.0, r);
        let ab = self.t_ab_of(a);
        if matches!(ab, track::AbNow::Is(x) if x != abilities::SYMBIOSIS) || matches!(self.rec(a).item, ItemState::Gone(_)) {
            return;
        }
        let stamp = self.rec(a).t.item_order;
        self.battle.t.symbiosis_back.push(track::SymbiosisBack { holder: a, stamp, ab });
    }

    pub(super) fn rows_of(&mut self, l: &Line) -> Result<(), Stop> {
        self.t_outcome(l)?;
        self.t_status(l)?;
        self.battle.t.no_wake = match l {
            Line::Activate(e) => e.effect.starts_with("ability: "),
            Line::Move { mv, .. } => mv == "Uproar",
            Line::EffectStart(e) => e.effect == "Uproar",
            _ => false,
        };
        match l {
            Line::Switch { kind, who, details, hp, tags } => self.switch_line(*kind, who, details, hp, tags, l)?,
            Line::DetailsChange { who, details, .. } => {
                let m = self.mon_of(who)?;
                if let Some(sp) = species_named(&details.species) {
                    self.t_form(m, sp, true);
                }
            }
            Line::FormeChange { who, species, .. } => {
                let m = self.mon_of(who)?;
                if let Some(sp) = species_named(species) {
                    self.t_form(m, sp, false);
                }
            }
            Line::Mega { who, stone, .. } => {
                let m = self.mon_of(who)?;
                let p = self.who(m)?;
                let stone = item_named(stone).unwrap_or(ItemId::NONE);
                let form = self.rec(m).form;
                self.rows.push(Row::MegaStone { p, stone });
                self.rows.push(Row::Mega { p, form });
                self.rec(m).mega = true;
                self.rec(m).t.this_result = cg_engine::sim::state::MoveResult::True;
                self.rec(m).t.this_sub_read = false;
                self.rec(m).item = ItemState::Held(stone);
                let own = self.t_own(m);
                self.t_ab_change(m, own);
                self.battle.sides[m.0 as usize].mega_spent = true;
                if self.turn_dec.is_some() {
                    for pos in 0..POSITIONS {
                        if self.ask.mon[m.0 as usize][pos] == Some(m.1) {
                            self.ask.mega[m.0 as usize][pos] = true;
                        }
                    }
                }
            }
            Line::Move { user, mv, target, tags } => self.move_line(user, mv, target, tags)?,
            Line::Cant { who, reason, args, tags } => {
                let m = self.mon_of(who)?;
                let p = self.who(m)?;
                let mv = args.first().and_then(|a| move_named(a)).unwrap_or(MoveId::NONE);
                let why = cant_why(reason);
                self.rows.push(Row::Cant { p, why, mv });
                // a cant line with another Pokémon's [of] (Armor Tail, Queenly Majesty): that one's move fails; a
                // blocking ability's line names its holder, the user of the move it names with no [of] the one moving
                let blocker = blocks_others(reason);
                let by = match self.tag_of(tags)?.filter(|&o| o != m) {
                    None if blocker => self.cur.filter(|c| c.user != m && c.mv == mv).map(|c| c.user),
                    by => by,
                };
                let mut instructed = false;
                match by {
                    Some(o) => {
                        if let Some(t) = self.battle.t.tally.as_mut().filter(|t| t.user == o) {
                            t.fail = true;
                        }
                        self.rec(o).t.this_result = cg_engine::sim::state::MoveResult::False;
                        self.rec(o).t.this_sub_read = false;
                        // an item swap stopped before it ran leaves both items as they were
                        if mv == moves::TRICK || mv == moves::SWITCHEROO {
                            let now = self.battle.t.order;
                            if self.battle.t.tricks.last().map_or(false, |x| x.user.0 == o && x.at == now) {
                                self.battle.t.tricks.pop();
                            }
                        }
                    }
                    None if blocker => {}
                    None => {
                        // an instructed move that could not be used is still a move action of its own
                        instructed = std::mem::take(&mut self.instructed) == Some(m);
                        if instructed {
                            self.battle.t.actor = None;
                        }
                        self.t_action(m);
                        self.battle.t.actor_instructed = instructed;
                        self.t_lock_stopped(m);
                        self.t_cant(m, reason);
                    }
                }
                // (after the move before it is over) a flinch stays until the turn's end, caused by a move that always
                // flinches, else the last move that can flinch, else the last Pokémon that hit it this turn
                if reason == "flinch" {
                    let turn = self.battle.turn;
                    let t = &self.rec(m).t;
                    let by = t.sure_flinch.filter(|x| x.1 == turn).or(t.flinch_hit.filter(|x| x.1 == turn)).map(|x| x.0);
                    let by = by.or(t.attacked.iter().rev().find(|h| h.this_turn).map(|h| h.source));
                    self.t_vol_add(m, conds::FLINCH, by);
                }
                self.moved = true;
                if why == Fx::Cond(conds::MUSTRECHARGE) {
                    if let Some(pos) = self.asked_pos(m) {
                        self.ask.label[m.0 as usize][pos] = Some(Label::new(Choice::Any, Why::Locked));
                    }
                } else if self.tag_of(tags)?.map_or(true, |o| o == m) && !instructed && !blocker {
                    // a cant line with another Pokémon's [of] (Armor Tail, Queenly Majesty) stops that one's move; an
                    // instructed move's cant line is no choice of its own
                    self.s_cant(m, mv);
                    self.cant_choice(m, (!mv.is_none()).then_some(mv));
                }
            }
            Line::Faint(w) => {
                let m = self.mon_of(&w.who)?;
                let p = self.who(m)?;
                self.rows.push(Row::Faint { p });
                self.t_faint(m);
                self.faints(m);
                // a faint after the residual (Perish Song) meets the side's replacement check at once
                if self.upkeep && self.bench(m.0 as usize) > 0 {
                    self.rec(m).t.faint_status = Status::None;
                }
            }
            Line::Damage(h) | Line::Heal(h) | Line::SetHp(h) => self.hp_line(l, h)?,
            Line::Status { who, status, tags } => {
                let m = self.mon_of(who)?;
                let p = self.who(m)?;
                let rest = tags.from() == Some("move: Rest");
                let by = match tags.from() {
                    Some(f) => fx_named(f, self.cur_mv()),
                    None => self.cur_mv().map_or(Fx::None, Fx::Move),
                };
                let of = self.who_opt(self.tag_of(tags)?)?;
                self.s_tag_item(m, tags, false);
                self.rows.push(Row::Status { p, st: *status, by, of, rest });
                let t = self.battle.turn;
                let late = self.residual;
                let r = self.rec(m);
                r.status = *status;
                r.status_turn = t;
                r.t.tox = 0;
                r.t.status_late = late;
            }
            Line::CureStatus { who, tags, .. } => {
                let m = self.mon_of(who)?;
                let p = self.who(m)?;
                self.s_tag_item(m, tags, false);
                let st = self.rec(m).status;
                self.rec(m).status = Status::None;
                self.rec(m).t.tox = 0;
                if !tags.has(&TagKind::Silent) {
                    let by = match tags.from() {
                        Some(f) => fx_named(f, self.cur_mv()),
                        None => match self.eaten {
                            Some((e, it)) if e == m => Fx::Item(it),
                            _ => Fx::None,
                        },
                    };
                    let st = if let Line::CureStatus { status, .. } = l { *status } else { st };
                    self.rows.push(Row::Cure { p, st, by });
                }
            }
            Line::Boost(b) | Line::Unboost(b) | Line::SetBoost(b) => self.boost_line(l, b)?,
            Line::ClearBoost(w) | Line::ClearNegativeBoost(w) | Line::InvertBoost(w) => {
                let m = self.mon_of(&w.who)?;
                self.s_tag_item(m, &w.tags, true);
                if let Some(ab) = w.tags.from().and_then(|f| f.strip_prefix("ability: ")).and_then(ability_named) {
                    let h = self.tag_of(&w.tags)?.unwrap_or(m);
                    let hp = self.who(h)?;
                    self.rows.push(Row::Ability { p: hp, ab, of: None });
                    self.rec(h).ability = Some(ab);
                    self.t_ab_shown(h, ab);
                }
                let r = self.rec(m);
                match l {
                    Line::ClearBoost(_) => r.boosts = [0; 7],
                    Line::ClearNegativeBoost(_) => r.boosts.iter_mut().for_each(|x| *x = (*x).max(0)),
                    _ => r.boosts.iter_mut().for_each(|x| *x = -*x),
                }
            }
            Line::ClearAllBoost { .. } => {
                for side in 0..2 {
                    for m in self.battle.sides[side].mons.iter_mut() {
                        m.boosts = [0; 7];
                    }
                }
            }
            Line::CopyBoost { who, other, .. } => {
                let (a, b) = (self.mon_of(who)?, self.mon_of(other)?);
                let x = self.rec(b).boosts;
                self.rec(a).boosts = x;
                // Psych Up copies the critical-hit states too, after dropping its user's own
                let crit = [conds::DRAGONCHEER, conds::FOCUSENERGY];
                self.rec(a).volatiles.retain(|v| !crit.contains(&v.c));
                for c in crit {
                    if let Some(v) = self.rec(b).volatiles.iter().find(|v| v.c == c).copied() {
                        let i = self.t_vol_add(a, c, Some(a));
                        self.rec(a).volatiles[i].data2 = v.data2;
                    }
                }
            }
            Line::SwapBoost { who, other, args, .. } => {
                let (a, b) = (self.mon_of(who)?, self.mon_of(other)?);
                let stats: Vec<usize> = match args.first() {
                    Some(s) if !s.is_empty() => s.split(", ").filter_map(stat_index).collect(),
                    _ => (0..7).collect(),
                };
                for k in stats {
                    let x = self.rec(a).boosts[k];
                    let y = self.rec(b).boosts[k];
                    self.rec(a).boosts[k] = y;
                    self.rec(b).boosts[k] = x;
                }
            }
            Line::EffectStart(e) => self.start_line(e)?,
            Line::EffectEnd(e) => self.end_line(e)?,
            Line::Activate(e) => self.activate_line(e)?,
            Line::SingleTurn(e) => self.singleturn_line(e)?,
            Line::SingleMove(e) => {
                let m = self.mon_of(&e.who)?;
                if !e.tags.has(&TagKind::Silent) {
                    if let Some(c) = cond_named(&e.effect) {
                        let p = self.who(m)?;
                        let of = self.who_opt(self.tag_of(&e.tags)?)?;
                        self.rows.push(Row::Once { p: Some(p), fx: Fx::Cond(c), of });
                    }
                }
                // Destiny Bond and Glaive Rush stay until the next move
                if let Some(c) = cond_named(&e.effect) {
                    let of_m = self.tag_of(&e.tags)?;
                    self.add_vol(m, c, of_m);
                }
            }
            Line::Prepare(e) => {
                let m = self.mon_of(&e.who)?;
                let p = self.who(m)?;
                let mv = move_named(&e.effect).unwrap_or(MoveId::NONE);
                if e.tags.has(&TagKind::Premajor) {
                    self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(mv), of: None });
                    // Chilly Reception's state was set at the turn's start, before this turn's other entries
                    if mv == moves::CHILLYRECEPTION {
                        self.t_vol_turn_start(m, conds::CHILLYRECEPTION);
                    }
                } else {
                    self.rows.push(Row::Prepare { p, mv });
                    self.t_prepare(m, mv);
                }
            }
            // a protection a contact move went through by its user's ability (shown on the line before)
            Line::ZBroken(w) => {
                let m = self.mon_of(&w.who)?;
                let p = self.who(m)?;
                if let Some(u) = self.cur.map(|c| c.user) {
                    if let Some(ab) = self.rec(u).ability.filter(|a| *a == abilities::PIERCINGDRILL || *a == abilities::UNSEENFIST) {
                        let of = self.who(u)?;
                        self.rows.push(Row::Once { p: Some(p), fx: Fx::Ability(ab), of: Some(of) });
                    }
                }
            }
            Line::MustRecharge(w) => {
                let m = self.mon_of(&w.who)?;
                let p = self.who(m)?;
                self.rows.push(Row::Volatile { p, c: conds::MUSTRECHARGE, detail: Detail::None, by: Fx::None, of: None });
                self.add_vol(m, conds::MUSTRECHARGE, None);
            }
            Line::Item(e) => {
                let m = self.mon_of(&e.who)?;
                let p = self.who(m)?;
                let item = item_named(&e.effect).unwrap_or(ItemId::NONE);
                self.s_item_line(&e.tags);
                let by = e.tags.from().map_or(Fx::None, |f| fx_named(f, self.cur_mv()));
                let of = self.who_opt(self.tag_of(&e.tags)?)?;
                let what = if matches!(by, Fx::Move(_)) { ItemWhat::Received } else { ItemWhat::Found };
                self.rows.push(Row::Item { p, item, what, of, by });
                // an item swapped in and used at once (White Herb): its use is written before it
                let swapped = matches!(e.tags.from(), Some("move: Trick" | "move: Switcheroo"));
                // the item came from the other Pokémon of the swap: its item was taken (Unburden starts)
                if let (true, Some(c)) = (swapped, self.cur) {
                    if let Some(o) = if c.user == m { c.target } else { Some(c.user) } {
                        let i = self.t_vol_add(o, conds::UNBURDEN, None);
                        self.rec(o).volatiles[i].if_ability = abilities::UNBURDEN;
                    }
                }
                if swapped && self.swap_used.take() == Some((m, item)) {
                    return Ok(());
                }
                if swapped {
                    let before = self.rec(m).item;
                    self.t_item_lost(m, before);
                }
                self.rec(m).item = ItemState::Held(item);
                // an item taken from the Pokémon named in [of]: its loss may have no line of its own
                if matches!(e.tags.from(), Some("move: Thief" | "move: Covet" | "ability: Pickpocket" | "ability: Magician")) {
                    if let Some(o) = self.tag_of(&e.tags)?.filter(|&o| o != m) {
                        if !matches!(self.rec(o).item, ItemState::Gone(_)) {
                            self.t_item_lost(o, ItemState::Held(item));
                            self.rec(o).item = ItemState::Gone(item);
                            let i = self.t_vol_add(o, conds::UNBURDEN, None);
                            self.rec(o).volatiles[i].if_ability = abilities::UNBURDEN;
                        }
                    }
                }
                // an item given or taken back (not one only revealed)
                if matches!(by, Fx::Move(_)) || matches!(e.tags.from(), Some("ability: Harvest" | "ability: Pickup" | "ability: Pickpocket" | "ability: Magician")) {
                    let o = self.t_next_order();
                    self.rec(m).t.item_order = o;
                    // the item's start: a Choice item drops the lock, Metronome starts its count
                    if item.data().is_choice {
                        self.rec(m).volatiles.retain(|v| v.c != conds::CHOICELOCK);
                        self.rec(m).t.first_used = None;
                    }
                    if item == items::METRONOME {
                        self.rec(m).volatiles.retain(|v| v.c != conds::METRONOME);
                        let i = self.t_vol_add(m, conds::METRONOME, None);
                        self.rec(m).volatiles[i].if_item = items::METRONOME;
                    }
                }
                // the item taken back from the last one used: Harvest and Recycle the holder's, Pickup a
                // Pokémon's that used it this turn
                match e.tags.from() {
                    Some("ability: Harvest" | "move: Recycle") => self.rec(m).t.last_item = None,
                    Some("ability: Pickup") => {
                        let from = (0..2usize)
                            .flat_map(|s| (0..POSITIONS).map(move |p| (s, p)))
                            .filter_map(|(s, p)| self.battle.alive_at(s, p).map(|r| (s as u8, r)))
                            .find(|&o| o != m && self.battle.sides[o.0 as usize].mons[o.1 as usize].t.last_item == Some(item));
                        if let Some(o) = from {
                            self.rec(o).t.last_item = None;
                        }
                    }
                    _ => {}
                }
            }
            Line::EndItem(e) => {
                let m = self.mon_of(&e.who)?;
                let p = self.who(m)?;
                let item = item_named(&e.effect).unwrap_or(ItemId::NONE);
                self.s_enditem_line(&e.tags);
                // a resist Berry's line can follow Symbiosis' gift: the gift stays held
                let given = matches!(self.rec(m).item, ItemState::Held(x) if x != item) && e.tags.has(&TagKind::Weaken);
                if e.tags.from().is_none() && matches!(self.cur_mv(), Some(moves::TRICK | moves::SWITCHEROO)) {
                    self.swap_used = Some((m, item));
                }
                if item == items::FOCUSSASH {
                    self.rec(m).t.endure_next = true;
                }
                // Cud Chew eating its Berry again: the held item, the last item and the item used this turn stay
                let reeat = e.tags.has(&TagKind::Eat) && e.tags.from().is_none() && self.rec(m).t.cud_eat;
                // a Berry eaten: Cud Chew eats it again at the end of the next turn (of this one, eaten in the
                // residual); its own eating ends it
                if e.tags.has(&TagKind::Eat) && e.tags.from().is_none() && item.data().is_berry {
                    let late = self.residual || self.upkeep;
                    let t = &mut self.rec(m).t;
                    t.cud = if std::mem::take(&mut t.cud_eat) { None } else { Some((item, if late { 1 } else { 2 }, late)) };
                }
                if !given && !reeat {
                    self.t_item_lost(m, ItemState::Held(item));
                    self.rec(m).item = ItemState::Gone(item);
                    // Unburden's state when its holder loses an item
                    let i = self.t_vol_add(m, conds::UNBURDEN, None);
                    self.rec(m).volatiles[i].if_ability = abilities::UNBURDEN;
                }
                if e.tags.has(&TagKind::Silent) {
                    return Ok(());
                }
                if e.tags.has(&TagKind::Weaken) {
                    let t = &mut self.rec(m).t;
                    t.last_item = Some(item);
                    t.used_item = true;
                    t.ate_berry = true;
                    self.rows.push(Row::Item { p, item, what: ItemWhat::Activated, of: None, by: Fx::None });
                    return Ok(());
                }
                let of = self.who_opt(self.tag_of(&e.tags)?)?;
                let (what, by) = match e.tags.from() {
                    None | Some("gem") => (ItemWhat::Used, Fx::None),
                    Some("stealeat") => (ItemWhat::Removed, e.tags.get(&TagKind::Move).and_then(move_named).map_or(Fx::None, Fx::Move)),
                    Some(f) => (ItemWhat::Removed, fx_named(f, self.cur_mv())),
                };
                self.rows.push(Row::Item { p, item, what, of, by });
                if e.tags.has(&TagKind::Eat) {
                    self.eaten = Some((m, item));
                }
                // a Gem used powers its holder's move: its state stays to the turn's end
                if e.tags.from() == Some("gem") {
                    self.add_vol(m, conds::GEM, None);
                }
                // a popped Air Balloon is not used
                let used = (matches!(e.tags.from(), None | Some("gem")) && item != items::AIRBALLOON) || e.tags.from() == Some("move: Fling");
                // a Berry flung: its target eats it when the move lands (not on its Substitute)
                if e.tags.from() == Some("move: Fling") && item.data().is_berry {
                    let missed = |t: (u8, u8)| self.battle.t.tally.as_ref().map_or(false, |x| x.targets.iter().any(|a| a.m == t && a.off) || x.subbed.contains(&t));
                    if let Some(t) = self.cur.filter(|c| c.user == m).and_then(|c| c.target).filter(|&t| !missed(t)) {
                        self.rec(t).t.ate_berry = true;
                    }
                }
                // a Berry stolen and eaten (Bug Bite, Pluck): the thief ate it
                if e.tags.from() == Some("stealeat") {
                    if let Some(o) = self.tag_of(&e.tags)? {
                        self.rec(o).t.ate_berry = true;
                    }
                }
                if reeat {
                    self.rec(m).t.ate_berry = true;
                } else if used {
                    let t = &mut self.rec(m).t;
                    t.last_item = Some(item);
                    t.used_item = true;
                    if e.tags.has(&TagKind::Eat) {
                        t.ate_berry = true;
                    }
                    self.symbiosis_back(m);
                } else if item == items::AIRBALLOON && e.tags.from().is_none() {
                    // a popped Air Balloon is no use of it, but Symbiosis still answers it
                    self.symbiosis_back(m);
                }
                // an Eject Button or Eject Pack used sends its holder out (not one knocked off or taken)
                let name = item.id();
                if used && (name == "ejectbutton" || name == "ejectpack") {
                    self.battle.t.leaving.push((m, MoveId::NONE));
                }
            }
            Line::Ability(e) => {
                let m = self.mon_of(&e.who)?;
                let p = self.who(m)?;
                let to = ability_named(&e.effect).unwrap_or(AbilityId::NONE);
                let from = e.args.first().filter(|a| a.as_str() != "boost").and_then(|a| ability_named(a));
                if to == abilities::CUDCHEW && from.is_none() {
                    self.rec(m).t.cud_eat = true;
                }
                self.s_ability_line(m, from, &e.tags);
                match from {
                    Some(from) => {
                        let by = e.tags.from().map_or(Fx::None, |f| fx_named(f, self.cur_mv()));
                        self.rows.push(Row::AbilityChange { p, from, to, by });
                        self.t_ab_change(m, track::AbNow::Is(to));
                    }
                    None => {
                        let of = self.who_opt(self.tag_of(&e.tags)?)?;
                        self.rows.push(Row::Ability { p, ab: to, of });
                        self.t_ab_shown(m, to);
                    }
                }
                self.rec(m).ability = Some(to);
            }
            Line::Transform { who, into, tags } => {
                let m = self.mon_of(who)?;
                let t = self.mon_of(into)?;
                let p = self.who(m)?;
                if let Some(f) = tags.from() {
                    if let Some(ab) = f.strip_prefix("ability: ").and_then(ability_named) {
                        self.rows.push(Row::Ability { p, ab, of: None });
                        self.t_ab_shown(m, ab);
                    }
                }
                let into = self.who(t)?;
                self.rows.push(Row::Transform { p, into });
                self.rec(m).transformed = Some(t);
                self.t_transform(m, t);
            }
            Line::Weather(f) => {
                if f.tags.has(&TagKind::Upkeep) {
                    return Ok(());
                }
                self.s_tag_ability(&f.tags);
                let w = if f.effect == "none" { Cond::NONE } else { cond_named(&f.effect).unwrap_or(Cond::NONE) };
                let by = f.tags.from().map_or(Fx::None, |x| fx_named(x, self.cur_mv()));
                let of = self.who_opt(self.tag_of(&f.tags)?)?;
                self.rows.push(Row::Weather { w, by, of });
                // set after the residual (a switch-in at the turn's end): the next turn's residual is its first
                let since = self.battle.turn + self.upkeep as u32;
                self.battle.weather = (!w.is_none()).then_some((w, since));
                self.battle.t.weather_by = self.tag_of(&f.tags)?.or(self.cur.map(|c| c.user));
                self.battle.t.weather_item = self.battle.t.weather_by.map_or(ItemState::Unknown, |b| self.rec(b).item);
            }
            Line::FieldStart(f) | Line::FieldEnd(f) => {
                let start = matches!(l, Line::FieldStart(_));
                if start {
                    self.s_tag_ability(&f.tags);
                }
                let c = cond_named(&f.effect).unwrap_or(Cond::NONE);
                let by = f.tags.from().map_or(Fx::None, |x| fx_named(x, self.cur_mv()));
                let of = if start { self.who_opt(self.tag_of(&f.tags)?)? } else { None };
                self.rows.push(Row::Field { c, start, by, of });
                let t = self.battle.turn + self.upkeep as u32;
                let terrain = c.id().ends_with("terrain");
                if terrain {
                    self.battle.terrain = start.then_some((c, t));
                    self.battle.t.terrain_by = if start { self.tag_of(&f.tags)?.or(self.cur.map(|c| c.user)) } else { None };
                    self.battle.t.terrain_item = self.battle.t.terrain_by.map_or(ItemState::Unknown, |b| self.rec(b).item);
                } else {
                    self.battle.rooms.retain(|x| x.0 != c);
                    self.battle.t.room_used.retain(|x| *x != c);
                    if start {
                        self.battle.rooms.push((c, t));
                    }
                }
            }
            Line::FieldActivate(f) => {
                let fx = match move_named(&f.effect) {
                    Some(m) => Fx::Move(m),
                    None => cond_named(&f.effect).map_or(Fx::None, Fx::Cond),
                };
                self.rows.push(Row::Once { p: None, fx, of: None });
            }
            Line::SideStart(s) | Line::SideEnd(s) => {
                let start = matches!(l, Line::SideStart(_));
                let side = s.side.0;
                let c = cond_named(&s.effect).unwrap_or(Cond::NONE);
                let by = s.tags.from().map_or(Fx::None, |x| fx_named(x, self.cur_mv()));
                let mut p = None;
                if !start {
                    let of = self.who_opt(self.tag_of(&s.tags)?)?;
                    // a hazard cleared by a move names the move's user and the hazard plainly
                    let clear = matches!(by, Fx::Move(m) if m == moves::DEFOG || m == moves::RAPIDSPIN || m == moves::MORTALSPIN);
                    let plain = !s.effect.starts_with("move: ");
                    if !(clear && HAZARDS.contains(&c.id()) && plain) {
                        p = of;
                    }
                }
                let what = if start { SideWhat::Start } else { SideWhat::End };
                self.rows.push(Row::Side { side, c, what, p, by });
                let t = self.battle.turn;
                let conds_ = &mut self.battle.sides[side as usize].conds;
                if start {
                    match conds_.iter_mut().find(|x| x.c == c) {
                        Some(x) => x.layers += 1,
                        None => {
                            conds_.push(CondRecord { c, layers: 1, since: t });
                            let o = self.t_next_order();
                            // a hazard laid by a hit (Ceaseless Edge, Stone Axe, Toxic Debris) is caused by the
                            // Pokémon hit
                            let on_hit = matches!(self.cur.map(|c| c.mv), Some(m) if m == moves::CEASELESSEDGE || m == moves::STONEAXE);
                            let hit = self.battle.t.tally.as_ref().and_then(|t| t.targets.last().map(|a| a.m));
                            let by = match self.battle.t.debris.take() {
                                Some(d) => Some(d),
                                None if on_hit => hit.or(self.cur.map(|c| c.user)),
                                None => self.cur.map(|c| c.user),
                            };
                            self.battle.sides[side as usize].t.cond_orders.push((c, o));
                            self.battle.sides[side as usize].t.cond_by.retain(|x| x.0 != c);
                            self.battle.sides[side as usize].t.cond_by.push((c, by));
                            let item = by.map_or(ItemState::Unknown, |b| self.rec(b).item);
                            self.battle.sides[side as usize].t.cond_item.retain(|x| x.0 != c);
                            self.battle.sides[side as usize].t.cond_item.push((c, item));
                        }
                    }
                } else {
                    conds_.retain(|x| x.c != c);
                    self.battle.sides[side as usize].t.cond_orders.retain(|x| x.0 != c);
                }
                self.battle.t.debris = None;
            }
            Line::SwapSideConditions { .. } => {
                let a = std::mem::take(&mut self.battle.sides[0].conds);
                let b = std::mem::take(&mut self.battle.sides[1].conds);
                self.battle.sides[0].conds = b;
                self.battle.sides[1].conds = a;
            }
            Line::Block(e) => {
                if let Ok(m) = self.mon_of(&e.who) {
                    self.s_block_item(m, e);
                    self.s_tag_item(m, &e.tags, true);
                }
                // a protecting ability shows on its holder (Aroma Veil, Sweet Veil, Flower Veil)
                if let Some(ab) = e.effect.strip_prefix("ability: ").and_then(ability_named) {
                    let m = self.mon_of(&e.who)?;
                    let h = self.tag_of(&e.tags)?.unwrap_or(m);
                    // an ally's ability shows; one blocking for its own holder writes no row
                    if h != m {
                        let p = self.who(h)?;
                        self.rows.push(Row::Ability { p, ab, of: None });
                    }
                    self.rec(h).ability = Some(ab);
                    self.t_ab_shown(h, ab);
                }
            }
            Line::Immune { who, tags, .. } => {
                if let Ok(m) = self.mon_of(who) {
                    self.s_tag_item(m, tags, false);
                }
                if let Some(ab) = tags.from().and_then(|f| f.strip_prefix("ability: ")).and_then(ability_named) {
                    let m = self.mon_of(who)?;
                    let p = self.who(m)?;
                    self.rows.push(Row::Ability { p, ab, of: None });
                    self.rec(m).ability = Some(ab);
                    self.t_ab_shown(m, ab);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A volatile starts on `m`, caused by the Pokémon `of` names, else by the running move's user.
    fn add_vol(&mut self, m: (u8, u8), c: Cond, of: Option<(u8, u8)>) -> usize {
        let src = of.or(self.cur.map(|x| x.user));
        self.t_vol_add(m, c, src)
    }

    /// Off the field: what lives on the field is left behind.
    fn leaves(&mut self, m: (u8, u8)) {
        self.t_left(m);
        self.rec(m).t.faint_status = Status::None;
        self.t_vols_clear(m);
        let r = self.rec(m);
        r.position = None;
        r.boosts = [0; 7];
        r.transformed = None;
        self.end_command(m);
        self.battle.t.leaving.retain(|x| x.0 != m);
    }

    /// Commander ends when either of the two faints or leaves.
    fn end_command(&mut self, m: (u8, u8)) {
        let side = m.0 as usize;
        // the engine's states: a Tatsugiri stops commanding when its partner goes; the partner keeps its own
        // state when the Tatsugiri goes
        for (k, x) in self.battle.sides[side].mons.iter_mut().enumerate() {
            if x.commanding == Some(m.1) {
                x.volatiles.retain(|v| v.c != conds::COMMANDING);
            }
            if k as u8 == m.1 || x.commanding == Some(m.1) {
                x.commanding = None;
            }
        }
    }

    fn faints(&mut self, m: (u8, u8)) {
        // a faint keeps the switch flags (Revival Blessing's move among them)
        let revived = self.rec(m).t.revived;
        self.t_left(m);
        self.rec(m).t.revived = revived;
        self.t_vols_clear(m);
        let r = self.rec(m);
        r.fainted = true;
        if let Some((_, max)) = r.hp {
            r.hp = Some((0, max));
        }
        r.hp_color = None;
        r.status = Status::None;
        r.boosts = [0; 7];
        r.transformed = None;
        self.end_command(m);
        if let Some(&(_, mv)) = self.battle.t.leaving.iter().find(|x| x.0 == m && x.1 != MoveId::NONE) {
            self.battle.t.fainted_pivots.push((m, mv));
        }
        self.battle.t.leaving.retain(|x| x.0 != m);
    }

    fn switch_line(&mut self, kind: SwitchKind, who: &Ident, details: &Details, hp: &Option<HpStatus>, tags: &Tags, l: &Line) -> Result<(), Stop> {
        let side = who.side as usize;
        if side >= 2 {
            return Err(self.unplaced(format!("an ident of side {}", who.side + 1)));
        }
        let pos = who.pos.ok_or_else(|| self.unplaced("a switch with no position".into()))? as usize;
        let r = self.entrant(side, l)?;
        let forced = kind == SwitchKind::Drag;
        let old = self.battle.sides[side].at[pos];
        // Baton Pass hands the stat stages on
        let passed = match old {
            Some(o) if tags.from() == Some("Baton Pass") => Some(self.battle.sides[side].mons[o as usize].boosts),
            _ => None,
        };
        // Baton Pass hands on the volatiles that copy, Shed Tail its Substitute; the source stays the old one
        let shed = tags.from() == Some("Shed Tail");
        let kept: Vec<VolRecord> = match old.filter(|&o| o != r && (passed.is_some() || shed)) {
            Some(o) => {
                let vs = &mut self.battle.sides[side].mons[o as usize].volatiles;
                let keep = |v: &VolRecord| if shed { v.c == conds::SUBSTITUTE } else { !v.c.data().no_copy };
                let kept: Vec<VolRecord> = vs.iter().filter(|v| keep(v)).map(|v| VolRecord { source: v.source.or(Some((side as u8, o))), ..*v }).collect();
                vs.retain(|v| !keep(v));
                kept
            }
            None => Vec::new(),
        };
        self.t_switch_in(side, r, old);
        if let Some(o) = old.filter(|&o| o != r) {
            if !self.battle.sides[side].mons[o as usize].fainted {
                // a chosen switch, or a pivot move's, calls back a Pokémon still standing
                let pivot = tags.from().and_then(move_named).filter(|m| m.data().self_switch == SelfSwitch::Yes);
                let chosen = !forced && self.turn_dec.is_some() && self.open == self.turn_dec && !self.moved;
                if chosen || pivot.is_some() {
                    let p = self.who((side as u8, o))?;
                    self.rows.push(Row::Withdraw { p, pivot });
                }
                // a locked Pokémon cannot choose a switch: its lock ended on its last use
                if chosen {
                    let om = (side as u8, o);
                    if let Some(v) = self.rec(om).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied() {
                        self.t_vol_drawn(v.ep, v.n, false);
                    }
                }
            }
            self.leaves((side as u8, o));
        }
        if !forced {
            self.chosen_switch(side, pos, r);
        }
        let p = self.who((side as u8, r))?;
        let t = self.battle.turn;
        let sp = species_named(&details.species);
        let rec = self.rec((side as u8, r));
        rec.position = Some(pos as u8);
        rec.seen = true;
        rec.entered = t;
        rec.boosts = passed.unwrap_or([0; 7]);
        rec.transformed = None;
        self.t_vols_clear((side as u8, r));
        self.rec((side as u8, r)).volatiles = kept;
        let rec = self.rec((side as u8, r));
        if let Some(sp) = sp {
            rec.form = sp;
        }
        if let Some(h) = hp {
            match h.hp {
                Hp::Value { hp, max, color } => {
                    rec.hp = Some((hp, max));
                    rec.hp_color = color;
                }
                Hp::Fainted => {
                    rec.hp = Some((0, rec.hp.map_or(100, |x| x.1)));
                    rec.hp_color = None;
                }
            }
            rec.status = h.status;
        }
        self.battle.sides[side].at[pos] = Some(r);
        self.battle.t.leaving.retain(|x| x.0 != (side as u8, r));
        self.rows.push(Row::Enter { p, forced });
        self.t_entered((side as u8, r));
        // a switch other than a drag sets the speed of the Pokémon coming in
        if !forced {
            let now = self.t_speed_now();
            self.rec((side as u8, r)).t.speed_in = Some(now);
        }
        // the Metronome item's count starts as it comes in (kept only when it holds the item), not in Magic Room
        let room = self.battle.rooms.iter().any(|x| x.0 == conds::MAGICROOM);
        if !room && !matches!(self.rec((side as u8, r)).item, ItemState::Gone(_)) {
            let i = self.t_vol_add((side as u8, r), conds::METRONOME, None);
            self.rec((side as u8, r)).volatiles[i].if_item = items::METRONOME;
        }
        Ok(())
    }

    fn move_line(&mut self, user: &Ident, mv: &str, target: &MoveTarget, tags: &Tags) -> Result<(), Stop> {
        let u = self.mon_of(user)?;
        let p = self.who(u)?;
        let m = move_named(mv).ok_or_else(|| self.unplaced("an unknown move".into()))?;
        let charged = self.s_charged(u, m);
        let from = tags.from();
        let own = match from {
            None => true,
            Some("move: Round") => m == moves::ROUND,
            _ => false,
        };
        let called_by = match from {
            None | Some("lockedmove") => Fx::None,
            Some("move: Round") if m == moves::ROUND => Fx::None,
            Some(f) => fx_named(f, None),
        };
        let t = match target {
            MoveTarget::Who(w) => Some(self.mon_of(w)?),
            _ => None,
        };
        let target_row = self.who_opt(t)?;
        self.rows.push(Row::Move { p, mv: m, target: target_row, called_by, priority: 0 });
        for &(c, _) in &self.battle.rooms {
            if (c == conds::GRAVITY || c == conds::WONDERROOM) && !self.battle.t.room_used.contains(&c) {
                self.battle.t.room_used.push(c);
            }
        }
        let instructed = std::mem::take(&mut self.instructed) == Some(u);
        let choice = if instructed { None } else { self.move_choice(u, m, target, tags)? };
        // Encore made earlier in the turn changed its move: the action keeps the location of a choice not shown
        let side = u.0 as usize;
        let encored = own && !instructed && choice.is_none() && !self.residual && (0..POSITIONS).any(|p| self.ask.mon[side][p] == Some(u.1) && matches!(self.ask.label[side][p], Some(Label { why: Why::Encored, .. })));
        let tloc = if encored { (Err(track::TlocUnknown::NotShown), track::TlocWatch::default()) } else { self.t_tloc(u, m, t, choice) };
        // an instructed move is a move action of its own
        if instructed {
            self.battle.t.actor = None;
        }
        // a locked or instructed line that keeps a hidden location uses it again
        let reused = (from == Some("lockedmove") || instructed) && choice.is_none() && !encored;
        let was_hidden = self.rec(u).t.tloc_unknown.is_some();
        let kept = reused && was_hidden && tloc.0.is_err();
        let acts = own || instructed || from == Some("lockedmove");
        self.t_move(u, m, from, own || instructed, t, tloc, tags.has(&TagKind::NoTarget), reused);
        // a line tagged as spread went at more than one target (Expanding Force in Psychic Terrain)
        if tags.has(&TagKind::Spread) {
            if let Some(t) = self.battle.t.tally.as_mut().filter(|t| t.user == u) {
                t.spread = true;
            }
            // a move at one foe that went at both pays Pressure for each foe standing
            if matches!(m.data().target, Target::Normal | Target::Any | Target::AdjacentFoe) {
                let foe = 1 - u.0 as usize;
                let foes: Vec<track::AbNow> = (0..POSITIONS).filter_map(|p| self.battle.alive_at(foe, p)).map(|r| self.t_pressure_ab((foe as u8, r))).collect();
                if let Some(c) = self.rec(u).t.charges.last_mut().filter(|c| c.mv == m && c.base > 0 && !c.against.is_empty()) {
                    c.against = foes;
                }
            }
        }
        if acts {
            self.rec(u).t.tloc_kept = kept;
        }
        self.battle.t.actor_instructed = instructed;
        if !self.residual {
            self.moved = true;
        }
        self.cur = Some(CurMove { user: u, mv: m, target: t, choice });
        if own && !instructed {
            let r = self.rec(u);
            r.last_move = Some(m);
            match r.moves.iter_mut().find(|x| x.0 == m) {
                Some(x) => x.1 += 1,
                None => r.moves.push((m, 1)),
            }
        } else if from == Some("lockedmove") {
            self.rec(u).last_move = Some(m);
        }
        self.s_move(u, m, own && !instructed && !charged);
        if m == moves::REVIVALBLESSING {
            self.reviver = self.pos_of(u).map(|pos| (u.0, pos));
        }
        if m.data().self_switch != SelfSwitch::No {
            self.battle.t.leaving.push((u, m));
        }
        // a condition set on a position: kept unless the move fails (one of a kind per position)
        if let Some((c, on_target)) = track::slot_cond_of(m) {
            let at = if on_target { t } else { Some(u) };
            if let Some((a, pos)) = at.and_then(|a| self.pos_of(a).map(|pos| (a, pos))) {
                let since = self.battle.turn;
                let slots = &mut self.battle.t.slots;
                if !slots.iter().any(|x| x.side == a.0 && x.pos == pos as u8 && x.c == c) {
                    slots.push(track::SlotRec { side: a.0, pos: pos as u8, c, src: u, since });
                }
            }
        }
        Ok(())
    }

    fn hp_line(&mut self, l: &Line, h: &HpLine) -> Result<(), Stop> {
        let m = self.mon_of(&h.who)?;
        let p = self.who(m)?;
        let (after, max, color) = match h.hp.hp {
            Hp::Value { hp, max, color } => (hp, max, color),
            Hp::Fainted => (0, self.rec(m).hp.map_or(100, |x| x.1), None),
        };
        let before = self.rec(m).hp.map_or(max, |x| x.0);
        // a hit survived at one HP left exactly one ('1' in a percent log's colour place)
        let one = std::mem::take(&mut self.rec(m).t.endure_next) && after == 1 && max == 100;
        let before_color = if self.rec(m).t.one_hp && before == 1 { Some('1') } else { self.rec(m).hp_color };
        self.rec(m).t.one_hp = one;
        if matches!(h.tags.from(), Some("psn" | "ability: Poison Heal")) {
            self.t_tox_line(m);
        }
        {
            let r = self.rec(m);
            if after == 0 && r.status != Status::None {
                r.t.faint_status = r.status;
                r.t.faint_time = r.status;
            }
            r.hp = Some((after, max));
            r.hp_color = color;
            if h.hp.status != Status::None || after == 0 {
                r.status = h.hp.status;
            }
        }
        if is_rb_heal(l) {
            if self.rec(m).position.is_some() {
                self.rec(m).t.inactive = true;
            }
            self.rec(m).fainted = false;
            self.rec(m).t.faint_status = Status::None;
            self.rows.push(Row::Revive { p });
            if let Some((s, pos)) = self.reviver {
                self.battle.t.slots.retain(|x| !(x.c == conds::REVIVALBLESSING && x.side == s && x.pos == pos));
            }
            return Ok(());
        }
        let from = h.tags.from();
        // Healing Wish is spent on the Pokémon it heals, and cures its status with no line of its own
        if from == Some("move: Healing Wish") {
            self.rec(m).status = Status::None;
            if let Some(pos) = self.pos_of(m) {
                self.battle.t.slots.retain(|x| !(x.c == conds::HEALINGWISH && x.side == m.0 && x.pos == pos as u8));
            }
        }
        // silent heals on the way out have no row (Regenerator)
        if from == Some("ability: Regenerator") && h.tags.has(&TagKind::Silent) {
            return Ok(());
        }
        let of_tag = self.tag_of(&h.tags)?;
        self.s_hp_item(m, from, of_tag);
        let heal = matches!(l, Line::Heal(_));
        if !heal && matches!(from, Some("Leech Seed") | Some("move: Leech Seed")) {
            self.seeded = Some(m);
        }
        let drained = if heal && from.is_none() && h.tags.has(&TagKind::Silent) { self.seeded.take() } else { None };
        let foreseen = match self.future_hit {
            Some((t, user, mv)) if t == m && from.is_none() && !heal => {
                self.future_hit = None;
                Some((user, mv))
            }
            _ => None,
        };
        let (cause, of) = match (from, foreseen) {
            (None, Some((user, mv))) => (Fx::Move(mv), Some(user).filter(|&u| u != m)),
            (None, _) if drained.is_some() => (Fx::Cond(conds::LEECHSEED), drained),
            (None, _) => match self.cur {
                Some(c) if c.user != m => (Fx::Move(c.mv), Some(c.user)),
                // a heal of the user from its foe (Strength Sap) names that foe
                Some(c) => (if heal { Fx::Move(c.mv) } else { Fx::Cost(c.mv) }, if heal { c.target.filter(|&t| t != m) } else { None }),
                None => (Fx::None, None),
            },
            (Some("move: Pain Split"), _) => {
                let other = match self.cur {
                    Some(c) if c.user == m => c.target,
                    Some(c) => Some(c.user),
                    None => None,
                };
                (Fx::Move(moves::PAINSPLIT), other)
            }
            // Shell Bell's line names the last Pokémon hit; the engine names the move's target
            (Some("item: Shell Bell"), _) => (fx_named("item: Shell Bell", self.cur_mv()), self.cur.and_then(|c| c.target).filter(|&o| o != m)),
            (Some(f), _) => (fx_named(f, self.cur_mv()), of_tag.filter(|&o| o != m)),
        };
        let of = self.who_opt(of)?;
        self.rows.push(Row::Hp { p, before, after, cause, of });
        // the move's cost taken after its hits
        if !heal && matches!(from, Some("Recoil" | "recoil" | "item: Life Orb" | "steelbeam" | "mindblown" | "highjumpkick" | "supercellslam" | "Spiky Shield")) {
            if let Some(t) = self.battle.t.tally.as_mut().filter(|t| t.user == m) {
                t.cost_after = true;
            }
        }
        // a damage line that moved no shown percent took at least one HP, unless a line showed the hit took
        // nothing (Disguise, Ice Face); with exact HP it took nothing
        let nothing = self.battle.t.tally.as_ref().map_or(false, |t| t.nothing.contains(&m));
        let unmoved = matches!(l, Line::Damage(_)) && after == before && after > 0;
        let lost_unseen = unmoved && max == 100 && !nothing;
        // a hit that took no HP (Disguise) is a hit of 0
        if unmoved && !lost_unseen && from.is_none() && foreseen.is_none() && drained.is_none() {
            self.t_hit(m, track::Dealt::default());
        }
        self.battle.t.future_entry = None;
        if !heal && (after < before || lost_unseen) {
            let dealt = track::Dealt { of: m, before, before_color, after, after_color: if one { Some('1') } else { color }, max };
            // a move's HP cost on its user (Substitute, Curse, Belly Drum) is direct damage: no hurt mark
            let cost = from.is_none() && foreseen.is_none() && self.cur.map_or(false, |c| c.user == m);
            // HP set by Pain Split, and Struggle's recoil (direct damage), leave no hurt mark
            let struggle = from == Some("recoil") && self.cur.map_or(false, |c| c.user == m && c.mv == moves::STRUGGLE);
            if !cost && !struggle && matches!(l, Line::Damage(_)) {
                self.rec(m).t.hurt = Some(dealt);
            }
            // a foreseen attack's hit: an entry on the target, the damage dealt kept on its user
            if let (None, Some((user, _))) = (from, foreseen) {
                let h = track::Hit { source: user, pos: self.pos_at_or_first(user), damage: dealt, numeric: true, this_turn: true };
                self.t_foreseen_hit(m, h);
                self.rec(user).t.last_damage = dealt;
                self.rec(user).t.sub_dealt = None;
            }
            if from.is_none() && foreseen.is_none() && drained.is_none() {
                self.t_hit(m, dealt);
            } else if from == Some("confusion") {
                self.t_lock_stopped(m);
                // an instructed move stopped by the hit in confusion is still a move action of its own
                if self.instructed == Some(m) {
                    self.instructed = None;
                    self.battle.t.actor = None;
                    self.t_action(m);
                    self.battle.t.actor_instructed = true;
                }
                // the hit in confusion stops the move before it is used
                self.rec(m).t.last_damage = dealt;
                self.rec(m).t.sub_dealt = None;
                self.rec(m).t.this_result = cg_engine::sim::state::MoveResult::False;
                self.rec(m).t.this_sub_read = false;
            }
            // Berserk's check waits after a move's single hit until the move's after-hit step
            // a hit in confusion is a move's too
            let by_move = (from.is_none() && drained.is_none() && foreseen.is_none() && self.cur.map_or(false, |c| c.user != m)) || from == Some("confusion");
            let multi = self.cur.map_or(false, |c| c.mv.data().multihit.1 > 0);
            // a foreseen hit's after-hit step runs at once, for a target it left standing only
            let fore_out = foreseen.is_some() && after == 0;
            let ab = self.t_ab_of(m);
            self.rec(m).t.pend = ((by_move && !multi) || fore_out).then_some(ab);
        }
        Ok(())
    }

    fn boost_line(&mut self, l: &Line, b: &BoostLine) -> Result<(), Stop> {
        let m = self.mon_of(&b.who)?;
        let p = self.who(m)?;
        let Some(k) = stat_index(&b.stat) else { return Ok(()) };
        let now = self.rec(m).boosts[k];
        let delta = match l {
            Line::SetBoost(_) => b.n.clamp(-6, 6) as i8 - now,
            Line::Unboost(_) => -(b.n as i8),
            _ => b.n as i8,
        };
        let by = match b.tags.from() {
            Some(f) => fx_named(f, self.cur_mv()),
            None => self.cur_mv().map_or(Fx::None, Fx::Move),
        };
        self.s_tag_item(m, &b.tags, false);
        if let (Line::SetBoost(_), Fx::Ability(ab)) = (l, by) {
            self.rows.push(Row::Ability { p, ab, of: None });
            self.t_ab_shown(m, ab);
        }
        self.rec(m).boosts[k] = (now + delta).clamp(-6, 6);
        // Stockpile counts the Defense and Special Defense stages its layers really raised
        if b.tags.from().is_none() && b.n != 0 && self.cur.map_or(false, |c| c.user == m && c.mv == moves::STOCKPILE) {
            if let Some(v) = self.rec(m).volatiles.iter_mut().find(|v| v.c == conds::STOCKPILE) {
                match k {
                    1 => v.data2 -= 1,
                    3 => v.data3 -= 1,
                    _ => {}
                }
            }
        }
        // Minimize's own state starts with its boost, with no line of its own
        if b.tags.from().is_none() && self.cur.map_or(false, |c| c.user == m && c.mv == moves::MINIMIZE) {
            self.t_vol_add(m, conds::MINIMIZE, None);
        }
        if delta > 0 {
            self.rec(m).t.raised = true;
        } else if delta < 0 {
            self.rec(m).t.lowered = true;
        }
        if b.n == 0 && !matches!(l, Line::SetBoost(_)) {
            return Ok(());
        }
        let mut by_stat = [0i8; 7];
        by_stat[k] = delta;
        self.rows.push(Row::Boost { p, by_stat, by });
        Ok(())
    }

    fn start_line(&mut self, e: &EffectLine) -> Result<(), Stop> {
        let m = self.mon_of(&e.who)?;
        let p = self.who(m)?;
        let eff = e.effect.as_str();
        let of = self.who_opt(self.tag_of(&e.tags)?)?;
        if eff == "typechange" || eff == "typeadd" {
            let o = self.tag_of(&e.tags)?;
            self.t_typeline(m, eff, e.args.first().map(String::as_str), o, e.tags.from());
            return Ok(());
        }
        let of_m = self.tag_of(&e.tags)?;
        if e.tags.has(&TagKind::Silent) {
            // a condition started with no message (Perish Song's first count, Throat Chop)
            let c = if eff.starts_with("perish") { Some(conds::PERISHSONG) } else { cond_named(eff) };
            if let Some(c) = c {
                self.add_vol(m, c, of_m);
            }
            return Ok(());
        }
        if eff == "ability: Slow Start" {
            self.rows.push(Row::Ability { p, ab: abilities::SLOWSTART, of: None });
            self.t_ab_shown(m, abilities::SLOWSTART);
            let t = &mut self.rec(m).t;
            t.slow = true;
            t.ab_data = 5;
            return Ok(());
        }
        if eff == "move: Future Sight" || eff == "Future Sight" || eff == "move: Doom Desire" || eff == "Doom Desire" {
            let mv = move_named(eff).unwrap_or(moves::FUTURESIGHT);
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(mv), of: None });
            if let Some(t) = self.cur.and_then(|c| c.target) {
                let at = (t.0, self.pos_of(t));
                self.future.retain(|x| x.1 != at);
                self.future.push((m, at));
            }
            return Ok(());
        }
        if eff == "Uproar" && e.tags.has(&TagKind::Upkeep) {
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Cond(conds::UPROAR), of: None });
            return Ok(());
        }
        let num = |prefix: &str| eff.strip_prefix(prefix).and_then(|x| x.parse::<i8>().ok());
        let (c, detail) = if let Some(n) = num("perish") {
            self.rows.push(Row::Volatile { p, c: conds::PERISHSONG, detail: Detail::Num(n), by: Fx::None, of });
            self.add_vol(m, conds::PERISHSONG, of_m);
            return Ok(());
        } else if let Some(n) = num("stockpile") {
            (conds::STOCKPILE, Detail::Num(n))
        } else {
            match cond_named(eff) {
                Some(c) if c == conds::DISABLE => (c, e.args.first().and_then(|a| move_named(a)).map_or(Detail::None, Detail::Move)),
                Some(c) if c == conds::ENCORE => {
                    self.encore_filled += 1;
                    self.encored(m);
                    (c, self.rec(m).last_move.map_or(Detail::None, Detail::Move))
                }
                Some(c) => (c, Detail::None),
                None => return Ok(()),
            }
        };
        let by = match e.tags.from() {
            Some(f) => fx_named(f, self.cur_mv()),
            None if e.tags.has(&TagKind::Fatigue) => Fx::Cond(conds::LOCKEDMOVE),
            None => self.cur_mv().map_or(Fx::None, Fx::Move),
        };
        match vol_start_show(c) {
            VolShow::Start => self.rows.push(Row::Volatile { p, c, detail, by, of }),
            VolShow::Once => self.rows.push(Row::Once { p: Some(p), fx: Fx::Cond(c), of }),
            VolShow::Silent => {}
        }
        // a locked move's last turn ends it in confusion: its drawn length is its uses
        if c == conds::CONFUSION && e.tags.has(&TagKind::Fatigue) {
            if let Some(v) = self.rec(m).volatiles.iter().find(|v| v.c == conds::LOCKEDMOVE).copied() {
                self.t_vol_drawn(v.ep, v.n + 1, false);
                self.rec(m).volatiles.retain(|x| x.c != conds::LOCKEDMOVE);
            }
        }
        // Smack Down brings a Pokémon down: its flight or bounce ends (its move is cancelled), and Magnet Rise
        if c == conds::SMACKDOWN {
            let (fly, bounce) = (Cond::from_id("fly"), Cond::from_id("bounce"));
            let charging = self.rec(m).volatiles.iter().any(|v| v.c == conds::TWOTURNMOVE && (Cond::from_id(v.mv.id()) == fly || Cond::from_id(v.mv.id()) == bounce));
            if charging {
                self.t_two_turn_end(m);
            }
            self.rec(m).volatiles.retain(|v| v.c != conds::MAGNETRISE);
        }
        // a Substitute frees its maker from a partial trap, with no line
        if c == conds::SUBSTITUTE {
            self.rec(m).volatiles.retain(|v| v.c != conds::PARTIALLYTRAPPED);
        }
        let i = self.add_vol(m, c, of_m);
        let v = &mut self.rec(m).volatiles[i];
        match detail {
            Detail::Move(mv) if c == conds::DISABLE => v.mv = mv,
            Detail::Num(n) if c == conds::STOCKPILE => v.data = n,
            _ => {}
        }
        Ok(())
    }

    fn end_line(&mut self, e: &EffectLine) -> Result<(), Stop> {
        let m = self.mon_of(&e.who)?;
        let p = self.who(m)?;
        let eff = e.effect.as_str();
        // Mimicry's types end with its terrain: the form's own come back
        if eff == "typechange" {
            self.rec(m).t.types = None;
        }
        let c = if e.tags.has(&TagKind::PartiallyTrapped) { Some(conds::PARTIALLYTRAPPED) } else { cond_named(eff) };
        // a Substitute broken by the running move: the move hit it
        if c == Some(conds::SUBSTITUTE) && e.tags.from().is_none() {
            if let Some(t) = self.battle.t.tally.as_mut().filter(|t| t.user != m) {
                t.touched = true;
                t.subbed.push(m);
            }
        }
        if let Some(c) = c {
            if let Some(v) = self.rec(m).volatiles.iter().find(|v| v.c == c).copied() {
                // the end a drawn length shows: confusion running out as it tries to move (not cured by a
                // Berry), a partial trap running out in the residual
                let berry = self.eaten.map_or(false, |x| x.0 == m);
                if c == conds::CONFUSION && e.tags.from().is_none() && !berry {
                    self.t_vol_drawn(v.ep, v.n + 1, false);
                } else if c == conds::PARTIALLYTRAPPED && self.residual && !e.tags.has(&TagKind::Silent) {
                    self.t_vol_drawn(v.ep, v.res + 1, false);
                }
            }
            self.t_vol_end(m, c);
        }
        if e.tags.has(&TagKind::Silent) {
            return Ok(());
        }
        if eff == "move: Future Sight" || eff == "move: Doom Desire" {
            let mv = move_named(eff).unwrap_or(moves::FUTURESIGHT);
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(mv), of: None });
            let at = (m.0, self.pos_of(m));
            if let Some((user, _)) = self.future.iter().find(|x| x.1 == at).copied() {
                self.future.retain(|x| x.1 != at);
                self.future_hit = Some((m, user, mv));
                self.battle.t.future_hit = Some((user, m));
            }
            self.battle.t.uid += 1;
            return Ok(());
        }
        if eff == "Slow Start" {
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Ability(abilities::SLOWSTART), of: None });
            return Ok(());
        }
        let Some(c) = c else { return Ok(()) };
        // Mental Herb's end of Attract and a spin's end of Leech Seed have their own rows
        let named = match e.tags.from() {
            Some(f) => (c == conds::ATTRACT && f == "item: Mental Herb") || (c == conds::LEECHSEED && f.starts_with("move: ")),
            None => false,
        };
        if vol_end_shown(c) || named {
            let by = e.tags.from().map_or(Fx::None, |f| fx_named(f, self.cur_mv()));
            self.rows.push(Row::VolatileEnd { p, c, by });
        }
        Ok(())
    }

    fn activate_line(&mut self, e: &EffectLine) -> Result<(), Stop> {
        let m = self.mon_of(&e.who)?;
        let p = self.who(m)?;
        let eff = e.effect.as_str();
        let of_m = self.tag_of(&e.tags)?;
        let of = self.who_opt(of_m)?;
        // Quick Claw and Quick Draw before the turn's actions: its move action goes first among its priority
        if (eff == "item: Quick Claw" || eff == "ability: Quick Draw") && self.turn_dec.is_some() && !self.moved {
            self.turn_quick.push(m);
        }
        if eff == "ability: Cud Chew" {
            self.rec(m).t.cud_eat = true;
        }
        // a hit it survives at one HP comes next
        if matches!(eff, "move: Endure" | "ability: Sturdy" | "item: Focus Band") {
            self.rec(m).t.endure_next = true;
        }
        // a move that breaks protection (Feint) ends the protection and the stall count
        if eff.strip_prefix("move: ").and_then(move_named).map_or(false, |x| x.data().breaks_protect) {
            let gone = [conds::BANEFULBUNKER, conds::KINGSSHIELD, conds::PROTECT, conds::SPIKYSHIELD, conds::STALL];
            self.rec(m).volatiles.retain(|v| !gone.contains(&v.c));
        }
        if eff == "confusion" {
            // its action starts: the move before it is over (an instructed move's action begins at its move line)
            self.t_end_move();
            if self.instructed != Some(m) {
                self.t_action(m);
            }
            if let Some(v) = self.rec(m).volatiles.iter_mut().find(|v| v.c == conds::CONFUSION) {
                v.n += 1;
            }
        }
        if eff.ends_with("Substitute") && e.tags.has(&TagKind::Damage) {
            self.rec(m).t.sub_hit = true;
        }
        if eff == "ability: Toxic Debris" {
            self.battle.t.debris = Some(m);
        }
        if (eff.ends_with("Substitute") && e.tags.has(&TagKind::Damage)) || eff == "ability: Disguise" || eff == "ability: Ice Face" {
            if let Some(t) = self.battle.t.tally.as_mut().filter(|t| t.user != m) {
                t.touched = true;
                if eff.ends_with("Substitute") {
                    t.subbed.push(m);
                } else {
                    t.nothing.push(m);
                }
            }
        }
        // Lock-On's state on its user, caused by its target
        if eff == "move: Lock-On" || eff == "move: Mind Reader" {
            self.t_vol_add(m, conds::LOCKON, of_m);
        }
        if eff == "trapped" {
            self.rows.push(Row::Volatile { p, c: conds::TRAPPED, detail: Detail::None, by: Fx::None, of: None });
            // Jaw Lock traps its user too, by the Pokémon it bit
            let by = of_m.or_else(|| self.cur.filter(|c| c.user == m).and_then(|c| c.target));
            let i = self.add_vol(m, conds::TRAPPED, by);
            // the trapper's side of the link: it keeps the last Pokémon it trapped
            if let Some(s) = self.rec(m).volatiles[i].source {
                if self.rec(s).position.is_some() && !self.rec(s).fainted {
                    let j = self.t_vol_add(s, conds::TRAPPER, Some(m));
                    self.rec(s).volatiles[j].source = Some(m);
                }
            }
            return Ok(());
        }
        if eff == "Skill Swap" {
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(moves::SKILLSWAP), of });
            // the user takes the target's ability and the target the user's (named for foes, blank for an ally)
            if let Some(t) = of_m {
                let named = |k: usize| e.args.get(k).filter(|a| !a.is_empty()).and_then(|a| ability_named(a)).map(track::AbNow::Is);
                let mine = named(0).unwrap_or(self.t_ab_of(t));
                let theirs = named(1).unwrap_or(self.t_ab_of(m));
                self.t_ab_change(m, mine);
                self.t_ab_change(t, theirs);
            }
            return Ok(());
        }
        if let Some(x) = eff.strip_prefix("item: ") {
            let item = item_named(x).unwrap_or(ItemId::NONE);
            self.rows.push(Row::Item { p, item, what: ItemWhat::Activated, of: None, by: Fx::None });
            // a Berry eaten from another (Bug Bite, Pluck) is not held
            if !e.tags.has(&TagKind::Consumed) {
                self.rec(m).item = ItemState::Held(item);
            }
            if item == items::LEPPABERRY {
                if let Some(mv) = e.args.first().and_then(|a| move_named(a)) {
                    self.t_pp_back(m, mv);
                }
            }
            return Ok(());
        }
        if let Some(x) = eff.strip_prefix("ability: ") {
            let ab = ability_named(x).unwrap_or(AbilityId::NONE);
            self.rec(m).ability = Some(ab);
            self.t_ab_shown(m, ab);
            self.s_ability_spread(ab, e);
            if ab == abilities::MUMMY {
                // the Mummy holder's ability spreads to the Pokémon named
                self.rows.push(Row::Ability { p, ab, of: None });
                if let Some(t) = e.args.first().and_then(|a| Ident::parse(a)) {
                    let tm = self.mon_of(&t)?;
                    let tp = self.who(tm)?;
                    let from = e.tags.get(&TagKind::Ability).and_then(ability_named).unwrap_or(AbilityId::NONE);
                    self.rows.push(Row::AbilityChange { p: tp, from, to: ab, by: Fx::Ability(ab) });
                    self.rec(tm).ability = Some(ab);
                    self.t_ab_change(tm, track::AbNow::Is(ab));
                }
                return Ok(());
            }
            // Symbiosis passes the holder's item to the ally that used its own
            if ab == abilities::SYMBIOSIS {
                self.s_symbiosis();
                if let (Some(item), Some(to)) = (e.args.first().and_then(|a| item_named(a)), of_m) {
                    self.t_item_lost(m, ItemState::Held(item));
                    self.rec(m).item = ItemState::Gone(item);
                    self.rec(to).item = ItemState::Held(item);
                    let o = self.t_next_order();
                    self.rec(to).t.item_order = o;
                    // as for an item given by a move: a Choice item starts with no lock
                    if item.data().is_choice {
                        self.rec(to).volatiles.retain(|v| v.c != conds::CHOICELOCK);
                        self.rec(to).t.first_used = None;
                    }
                }
            }
            if ab == abilities::COMMANDER {
                if let Some(d) = of_m {
                    self.rec(m).commanding = Some(d.1);
                    self.t_vol_add(m, conds::COMMANDING, None);
                    self.t_vol_add(d, conds::COMMANDED, Some(m));
                }
                self.commanded(m);
            }
            if ab.id() == "emergencyexit" || ab.id() == "wimpout" {
                self.battle.t.leaving.push((m, MoveId::NONE));
            }
            if let Some(c) = self.cur {
                // Lightning Rod and Storm Drain take a move aimed elsewhere
                // a line with no target taken before its charge line: the charge is aimed at the taker
                if (ab.id() == "lightningrod" || ab.id() == "stormdrain") && c.target.is_none() && c.user.0 != m.0 {
                    self.battle.t.charge_taken = Some((c.user, m));
                }
                if (ab.id() == "lightningrod" || ab.id() == "stormdrain") && c.target == Some(m) {
                    if let Some((s, pos)) = c.choice {
                        if let Some(Label { choice: Choice::Move { mv, mega, .. }, .. }) = self.ask.label[s as usize][pos as usize] {
                            self.ask.label[s as usize][pos as usize] = Some(Label::new(Choice::Move { mv, aim: Aim::Any, mega }, Why::Absorbed));
                            // the location it was aimed at is not shown
                            let fill = self.t_first_foe(c.user);
                            let t = &mut self.rec(c.user).t;
                            t.tloc_fill = fill;
                            t.tloc = None;
                            t.tloc_unknown = Some(track::TlocUnknown::NotShown);
                            t.tloc_watch = track::TlocWatch::default();
                            t.tloc_ep += 1;
                        }
                    }
                    // a charge fired at the Pokémon that took it: the location its first turn kept is not shown
                    if let Some((_, _, v)) = self.rec(c.user).t.fired.filter(|f| f.0 == self.battle.turn) {
                        self.battle.t.drawn.retain(|d| !(d.0 == v.ep && !d.2));
                    }
                    // a locked or instructed line that named the Pokémon that took it settles no hidden location:
                    // the location stays hidden, used again
                    if c.choice.is_none() {
                        let t = &mut self.rec(c.user).t;
                        match t.tloc_settled_now.take() {
                            Some(true) => {
                                t.tloc_settled.pop();
                                t.tloc = None;
                                t.tloc_unknown = Some(track::TlocUnknown::NotShown);
                                t.tloc_watch = track::TlocWatch::default();
                                t.tloc_kept = true;
                            }
                            // a drawn location stays drawn, not shown
                            Some(false) => {
                                t.tloc_settled.pop();
                                t.tloc_watch.shown = None;
                                if t.tloc_unknown.is_none() && t.tloc_watch.abs.is_empty() {
                                    t.tloc = None;
                                    t.tloc_unknown = Some(track::TlocUnknown::Drawn);
                                }
                            }
                            None => {}
                        }
                    }
                }
            }
            self.rows.push(Row::Ability { p, ab, of });
            return Ok(());
        }
        let Some(x) = eff.strip_prefix("move: ") else { return Ok(()) };
        let Some(mv) = move_named(x) else { return Ok(()) };
        if let (true, Some(t)) = (mv == moves::GUARDSPLIT || mv == moves::POWERSPLIT || mv == moves::SPEEDSWAP, of_m) {
            let (a, b) = ((m, self.rec(m).t.stat_sets, self.rec(m).form), (t, self.rec(t).t.stat_sets, self.rec(t).form));
            self.battle.t.splits.push((mv, a, b));
        }
        // Spite and the like: the move and the PP lost
        if e.args.len() == 2 && e.args[1].parse::<u8>().is_ok() {
            if let Some(lost_mv) = move_named(&e.args[0]) {
                let lost = e.args[1].parse().unwrap_or(0);
                self.rows.push(Row::Pp { p, mv: lost_mv, lost, by: Fx::Move(mv) });
                self.t_pp_lost(m, lost_mv, lost);
                return Ok(());
            }
        }
        if mv == moves::POLTERGEIST {
            if let Some(item) = e.args.first().and_then(|a| item_named(a)) {
                self.rows.push(Row::Item { p, item, what: ItemWhat::Found, of: None, by: Fx::Move(mv) });
                self.rec(m).item = ItemState::Held(item);
                return Ok(());
            }
        }
        let trap = mv.data().volatile_status == conds::PARTIALLYTRAPPED || mv.data().secondaries.iter().any(|s| s.volatile_status == conds::PARTIALLYTRAPPED);
        if trap {
            self.rows.push(Row::Volatile { p, c: conds::PARTIALLYTRAPPED, detail: Detail::Move(mv), by: Fx::None, of });
            let i = self.add_vol(m, conds::PARTIALLYTRAPPED, of_m);
            self.rec(m).volatiles[i].mv = mv;
            return Ok(());
        }
        if e.tags.has(&TagKind::Broken) {
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(mv), of });
            return Ok(());
        }
        if let Some(c) = Cond::from_id(mv.id()) {
            if c.id() == "stickyweb" {
                self.rows.push(Row::Side { side: m.0, c, what: SideWhat::Acted, p: Some(p), by: Fx::None });
            }
            // Lock-On's line is its once row
            if c == conds::LOCKON {
                self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(mv), of });
            }
            // a protection, a condition that acted or blocked: no row a view reads
            return Ok(());
        }
        self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(mv), of });
        Ok(())
    }

    fn singleturn_line(&mut self, e: &EffectLine) -> Result<(), Stop> {
        let m = self.mon_of(&e.who)?;
        let p = self.who(m)?;
        let eff = e.effect.as_str();
        let of_m = self.tag_of(&e.tags)?;
        let of = self.who_opt(of_m)?;
        if eff == "move: Instruct" {
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Move(moves::INSTRUCT), of });
            self.instructed = Some(m);
            return Ok(());
        }
        let own = self.cur.filter(|c| c.user == m).map(|c| c.mv.id());
        let c = match eff {
            "Protect" => own.filter(|x| PROTECT_PLAIN.contains(x)).and_then(Cond::from_id).unwrap_or(conds::PROTECT),
            "move: Protect" => own.filter(|x| PROTECT_MOVE.contains(x)).and_then(Cond::from_id).unwrap_or(conds::PROTECT),
            _ => match cond_named(eff) {
                Some(c) => c,
                None => return Ok(()),
            },
        };
        // Gravity brings a Pokémon down: its flight, its charge and Magnet Rise end
        if c == conds::GRAVITY {
            let down = [conds::BOUNCE, conds::FLY, conds::TWOTURNMOVE, conds::MAGNETRISE];
            self.rec(m).volatiles.retain(|v| !down.contains(&v.c));
            self.rows.push(Row::Once { p: Some(p), fx: Fx::Cond(c), of: None });
            return Ok(());
        }
        if c == conds::FOLLOWME || c == conds::RAGEPOWDER {
            self.redirectors.push(m);
        }
        // the guards are side conditions: each draws an effect order
        let guard = c == conds::WIDEGUARD || c == conds::QUICKGUARD;
        if guard {
            let o = self.t_next_order();
            // the guard stands on its user's side until the residual
            let side = m.0 as usize;
            let t = self.battle.turn;
            if !self.battle.sides[side].conds.iter().any(|x| x.c == c) {
                self.battle.sides[side].conds.push(CondRecord { c, layers: 1, since: t });
                let sd = &mut self.battle.sides[side].t;
                sd.cond_orders.retain(|x| x.0 != c);
                sd.cond_orders.push((c, o));
                sd.cond_by.retain(|x| x.0 != c);
                sd.cond_by.push((c, Some(m)));
            }
        } else {
            self.add_vol(m, c, of_m);
        }
        // a protecting move that worked (the guards too) starts or extends its user's stall count
        let mine = self.cur.map_or(false, |x| x.user == m);
        if mine && (guard || STALLING.contains(&c)) {
            self.add_vol(m, conds::STALL, None);
            if let Some(t) = self.battle.t.tally.as_mut() {
                t.stalled = true;
            }
        }
        // a charge of the Pokémon's own (an Encore can put it there) names no other
        let own_charge = c == conds::FOCUSPUNCH || c == conds::BEAKBLAST;
        let of = match (of, self.cur) {
            (None, Some(cm)) if cm.user != m && !own_charge => Some(self.who(cm.user)?),
            (x, _) => x,
        };
        self.rows.push(Row::Once { p: Some(p), fx: Fx::Cond(c), of });
        Ok(())
    }
}
