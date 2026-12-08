//! The reveals of each Pokémon's brought build (`MonRecord.shown`) and the item lines that tell items may have
//! changed hands (`DBattle.items_moved`, `DBattle.unlisted_item_lines`). Nothing here changes any other part
//! of the record. A reveal whose owner a line does not tell surely is not kept.

use super::*;
use crate::reveal::ItemCause;

/// What the reading keeps for the reveals between lines.
#[derive(Clone, Debug, Default)]
pub(super) struct Watch {
    /// Pokémon that used a dance move this turn (Dancer may copy it)
    danced: Vec<(u8, u8)>,
    /// Pokémon whose ability a line changed or copied, with their entry count then: no later line of the same
    /// stay shows their own ability
    changed: Vec<((u8, u8), u32)>,
}

/// Items whose cause tag names the Pokémon in `[of]` as the holder (the line's Pokémon was hurt by it).
const HOLDER_IN_OF: [&str; 3] = ["rockyhelmet", "jabocaberry", "rowapberry"];

fn tag_item(tags: &Tags) -> Option<ItemId> {
    tags.from().and_then(|f| f.strip_prefix("item: ")).and_then(item_named)
}

impl Follower {
    fn s_rec(&self, m: (u8, u8)) -> &MonRecord {
        &self.battle.sides[m.0 as usize].mons[m.1 as usize]
    }

    /// The Pokémon `[of]` names, when the reader can place it.
    fn s_of(&self, tags: &Tags) -> Option<(u8, u8)> {
        tags.of().and_then(|w| self.mon_of(&w).ok())
    }

    /// A new turn: the dance moves of the last are forgotten.
    pub(super) fn s_turn(&mut self) {
        self.watch.danced.clear();
    }

    /// Whether `u`'s move line of `mv` is the second line of a charge it started (the first decided).
    pub(super) fn s_charged(&self, u: (u8, u8), mv: MoveId) -> bool {
        self.s_rec(u).volatiles.iter().any(|v| v.c == conds::TWOTURNMOVE && v.mv == mv)
    }

    /// A move line of `u`: `own` when it is the Pokémon's own action (no `[from]`, not instructed, not a
    /// charge's second line).
    pub(super) fn s_move(&mut self, u: (u8, u8), mv: MoveId, own: bool) {
        if mv.data().flags & flag::DANCE != 0 {
            self.watch.danced.push(u);
        }
        let r = &mut self.battle.sides[u.0 as usize].mons[u.1 as usize];
        if own && r.transformed.is_none() && mv != moves::STRUGGLE && !r.shown.moves.contains(&mv) {
            r.shown.moves.push(mv);
        }
    }

    /// A `cant` line of `m` naming `mv`, before the choice is taken from it: the move is its own when the line
    /// is its own asked choice, it is not transformed, the move is not Struggle, and no other Pokémon used a
    /// dance move this turn.
    pub(super) fn s_cant(&mut self, m: (u8, u8), mv: MoveId) {
        if mv.is_none() || mv == moves::STRUGGLE || self.residual || self.asked_pos(m).is_none() {
            return;
        }
        if self.battle.t.actor_instructed || self.watch.danced.iter().any(|&d| d != m) {
            return;
        }
        let r = &mut self.battle.sides[m.0 as usize].mons[m.1 as usize];
        if r.transformed.is_none() && !r.shown.moves.contains(&mv) {
            r.shown.moves.push(mv);
        }
    }

    /// A line showed `a` as `m`'s ability now: its base ability when nothing could have changed it.
    pub(super) fn s_ability(&mut self, m: (u8, u8), a: AbilityId) {
        let r = self.s_rec(m);
        let changed = self.watch.changed.contains(&(m, r.t.entries));
        if r.shown.ability.is_some() || changed || r.t.ab_changed || r.transformed.is_some() || r.mega || r.form.data().is_mega {
            return;
        }
        // an ability its species cannot have is not its own (a form's or a copy's)
        if a == AbilityId::NONE || !r.species.data().abilities.contains(&a) {
            return;
        }
        self.battle.sides[m.0 as usize].mons[m.1 as usize].shown.ability = Some(a);
    }

    /// An `-ability` line of `m` showing `to`, with the ability it had before (`from`) when the line names it.
    /// A line with a cause or a former ability is a change or a copy: the ability before it is the base one
    /// when nothing changed it earlier, and the new one is never the base one.
    pub(super) fn s_ability_line(&mut self, m: (u8, u8), from: Option<AbilityId>, tags: &Tags) {
        let tagged = tags.from().is_some();
        if from.is_none() && !tagged {
            return;
        }
        // a copy by its own ability (Trace, Receiver) names that ability in the tag
        let before = from.or_else(|| tags.from().and_then(|f| f.strip_prefix("ability: ")).and_then(ability_named));
        if let Some(b) = before {
            self.s_ability(m, b);
        }
        // the line's own showing of the new ability follows in its arm, and is not the base one
        self.s_changed(m);
    }

    fn s_changed(&mut self, m: (u8, u8)) {
        let e = self.s_rec(m).t.entries;
        self.watch.changed.push((m, e));
    }

    /// An `-activate` line of a holder's ability (`ab`): Mummy and Lingering Aroma give it to the Pokémon the
    /// first argument names, whose ability before is in the `[ability]` tag.
    pub(super) fn s_ability_spread(&mut self, ab: AbilityId, e: &EffectLine) {
        if ab != abilities::MUMMY && ab != abilities::LINGERINGAROMA {
            return;
        }
        let Some(t) = e.args.first().and_then(|a| Ident::parse(a)) else { return };
        let Ok(tm) = self.mon_of(&t) else { return };
        if let Some(before) = e.tags.get(&TagKind::Ability).and_then(ability_named) {
            self.s_ability(tm, before);
        }
        self.s_changed(tm);
    }

    /// A line that names an ability in its cause and its holder in `[of]` (weather, terrain).
    pub(super) fn s_tag_ability(&mut self, tags: &Tags) {
        let Some(a) = tags.from().and_then(|f| f.strip_prefix("ability: ")).and_then(ability_named) else { return };
        let Some(h) = self.s_of(tags) else { return };
        self.s_ability(h, a);
    }

    fn s_item_of(&mut self, h: (u8, u8), item: ItemId) {
        // a Berry's effect may be another's eating it (Bug Bite, Pluck, Fling): its holder shows by its own line
        if item.is_none() || item.data().is_berry {
            return;
        }
        self.s_item_held(h, item);
    }

    fn s_item_held(&mut self, h: (u8, u8), item: ItemId) {
        if item.is_none() {
            return;
        }
        let s = &mut self.battle.sides[h.0 as usize].mons[h.1 as usize].shown;
        if s.item_cause.is_none() {
            s.item_cause = Some(item);
        }
    }

    /// An HP line of `m` with its cause and `[of]`: Rocky Helmet and the like are `[of]`'s, Shell Bell and every
    /// other item the line's own Pokémon's (when `[of]` names no other).
    pub(super) fn s_hp_item(&mut self, m: (u8, u8), from: Option<&str>, of: Option<(u8, u8)>) {
        let Some(item) = from.and_then(|f| f.strip_prefix("item: ")).and_then(item_named) else { return };
        if HOLDER_IN_OF.contains(&item.id()) {
            // the holder's own effect on the attacker (Jaboca and Rowap are eaten by their holder only)
            if let Some(o) = of.filter(|&o| o != m) {
                self.s_item_held(o, item);
            }
        } else if item == items::SHELLBELL || of.map_or(true, |o| o == m) {
            self.s_item_of(m, item);
        }
    }

    /// A line of `m` whose cause names an item: the holder is `[of]` when `of_first` and present, else `m` (and
    /// with `of_first` off, nothing when `[of]` names another).
    pub(super) fn s_tag_item(&mut self, m: (u8, u8), tags: &Tags, of_first: bool) {
        let Some(item) = tag_item(tags) else { return };
        let of = self.s_of(tags);
        match (of_first, of) {
            (true, Some(o)) => self.s_item_of(o, item),
            (_, None) => self.s_item_of(m, item),
            (false, Some(o)) if o == m => self.s_item_of(m, item),
            _ => {}
        }
    }

    /// A `-block` line of `m` naming an item as its effect: `[of]` else `m` holds it.
    pub(super) fn s_block_item(&mut self, m: (u8, u8), e: &EffectLine) {
        let Some(item) = e.effect.strip_prefix("item: ").and_then(item_named) else { return };
        let h = self.s_of(&e.tags).unwrap_or(m);
        self.s_item_of(h, item);
    }

    fn s_unlisted(&mut self, kind: &str, cause: &str) {
        self.battle.items_moved = true;
        let key = format!("{} {}", kind, cause);
        let v = &mut self.battle.unlisted_item_lines;
        match v.iter_mut().find(|x| x.0 == key) {
            Some(x) => x.1 += 1,
            None => v.push((key, 1)),
        }
    }

    /// An `-item` line: a cause that moves or returns an item turns the item test off; a cause not on the
    /// table does too, and is counted.
    pub(super) fn s_item_line(&mut self, tags: &Tags) {
        self.s_item_cause(true, tags);
    }

    /// An `-enditem` line: a move's cause (Knock Off, Thief, Fling, ...) turns the item test off; a cause not
    /// on the table does too, and is counted.
    pub(super) fn s_enditem_line(&mut self, tags: &Tags) {
        self.s_item_cause(false, tags);
    }

    fn s_item_cause(&mut self, item_line: bool, tags: &Tags) {
        match (crate::reveal::item_cause(item_line, tags.from()), tags.from()) {
            (ItemCause::Keeps, _) => {}
            (ItemCause::Moves, _) => self.battle.items_moved = true,
            (ItemCause::Unlisted, f) => self.s_unlisted(if item_line { "-item" } else { "-enditem" }, f.unwrap_or("")),
        }
    }

    /// Symbiosis passed an item on.
    pub(super) fn s_symbiosis(&mut self) {
        self.battle.items_moved = true;
    }
}
