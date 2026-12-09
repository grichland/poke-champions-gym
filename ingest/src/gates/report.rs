//! The printed sections shared by the gate tools.

/// The play check's sample must hold at least this many tapes.
pub const PLAY_MIN_TAPES: usize = 200;

/// The state, options, play, repeat and rule sections.
pub fn report_state(s: &super::state::StateCounts, tapes: bool) {
    println!("STATE decisions {} built {} build errors {} (must be 0); decisions with no record {} (must be 0)", s.decisions, s.built, s.build_errors, s.no_record);
    println!("STATE differing paths by field (must be 0):");
    for (k, n) in &s.by_field {
        println!("  {:40} {}", k, n);
    }
    for (k, n) in s.exempt.iter().filter(|e| e.0 != super::state::RELATIVE_AFTER_SWAP) {
        println!("EXEMPTION {}: differing paths {}", k, n);
    }
    zero_cases("EXEMPTION", &s.exempt);
    relative_lines("STATE", &s.exempt, &s.outside);
    for (k, n) in &s.proposed {
        println!("STATE proposed, not exempt (still mismatches): {}: differing paths {}", k, n);
    }
    println!("STATE fills outside their condition or bound (still mismatches; must be 0): {}", s.outside.values().sum::<usize>());
    for (k, n) in &s.outside {
        println!("  {:90} {}", k, n);
    }
    println!("STATE hidden locations left as a placeholder, no real location (must be 0): {}", s.tloc_placeholder);
    if !tapes {
        println!(
            "STATE damage amounts filled from a percent log, checked against the two logged percents {}; the engine's amount outside them {} (must be 0)",
            s.damage_checked, s.damage_outside
        );
    }
    println!("STATE decisions equal {} of {}; mismatched paths and damage amounts outside {} (must be 0)", s.equal, s.built, s.mismatches());
    println!("STATE the rig's snapshot: equal {}; disagreeing with the paths {} (must be 0)", s.snap_equal, s.snap_disagree);
    println!("OPTIONS positions compared {} equal {}; differing parts by name (must be 0):", s.opt_positions, s.opt_equal);
    for (k, n) in &s.opt_by_field {
        println!("  {:40} {}", k, n);
    }
    for (k, n) in &s.opt_exempt {
        println!("EXEMPTION (options) {}: differing parts {}", k, n);
    }
    println!("OPTIONS mismatched parts {} (must be 0)", s.opt_mismatches());
    // the request, play and repeat sections are the tapes'
    if tapes {
        println!("OPTIONS Showdown's request as a second oracle: parts compared {}; positions not compared {}", s.oracle_compared, s.oracle_skipped.values().sum::<usize>());
        for (k, n) in &s.oracle_skipped {
            println!("  not compared: {:40} {}", k, n);
        }
        for (k, n) in &s.oracle_truth {
            println!("  the engine's own State against the request, {:20} {} (the projection's own error)", k, n);
        }
        for (k, n) in &s.oracle_built {
            println!("  the built State against the request, {:28} {}", k, n);
        }
        println!(
            "OPTIONS request entries of a move disabled by a hidden effect, compared as Showdown shows them to the last position in play (usable): built State {} engine's own {} (the hidden flag itself is an options part above)",
            s.oracle_hidden_built, s.oracle_hidden_truth
        );
        for (k, n) in &s.oracle_exempt {
            println!("EXEMPTION (request) {}: differing parts {}", k, n);
        }
        println!("OPTIONS built State against the request: mismatched parts {} (must be 0)", s.oracle_mismatches());
        println!(
            "PLAY tapes in the seeded sample {} (must be at least {}); steps played {} equal {}; replaces in the middle of a turn skipped {}; step errors {}",
            s.play_tapes, PLAY_MIN_TAPES, s.play_steps, s.play_equal, s.play_skipped_mid, s.play_errors
        );
        for (k, n) in &s.play_by_field {
            println!("  {:40} {}", k, n);
        }
        for (k, n) in s.play_exempt.iter().filter(|e| e.0 != super::state::RELATIVE_AFTER_SWAP) {
            println!("EXEMPTION (play) {}: differing paths {}", k, n);
        }
        zero_cases("EXEMPTION (play)", &s.play_exempt);
        relative_lines("PLAY", &s.play_exempt, &s.play_outside);
        for (k, n) in &s.play_proposed {
            println!("PLAY proposed, not exempt (still mismatches): {}: differing paths {}", k, n);
        }
        let stale = crate::build::fill_text(crate::build::STALE_FLAGS);
        println!(
            "PLAY turn-start flags of a Pokémon off the field: exempt while off the field after the step {}; on the field there (mismatches) {}",
            s.play_exempt.get(stale).copied().unwrap_or(0),
            s.play_outside.get(super::state::OUT_STALE_ON).copied().unwrap_or(0)
        );
        println!("PLAY fills outside their condition or bound (still mismatches; must be 0): {}", s.play_outside.values().sum::<usize>());
        for (k, n) in &s.play_outside {
            println!("  {:90} {}", k, n);
        }
        println!("PLAY mismatched paths and step errors {} (must be 0)", s.play_mismatches());
        println!("REPEAT tapes read twice {}; differing in steps, records or States {} (must be 0)", s.repeat_tapes, s.repeat_differ);
    }
    println!("RULES the builder's fill rules: times set, times equal to the engine's value");
    for (k, (n, ok)) in &s.fill_rules {
        println!("  {:90} {:8} {:8}", k, n, ok);
    }
}

/// The named cases printed with their count when none was met.
pub fn zero_cases(label: &str, exempt: &std::collections::BTreeMap<String, usize>) {
    let name = crate::build::fill_text(crate::build::COMMANDING_DRAW);
    if !exempt.contains_key(name) {
        println!("{} {}: differing paths 0", label, name);
    }
}

/// The orders after a failed item swap with a hidden target compared by the relative order of the known
/// entries: the paths equal so, and the known pairs in another order (must be 0; they are also mismatches).
pub fn relative_lines(section: &str, exempt: &std::collections::BTreeMap<String, usize>, outside: &std::collections::BTreeMap<String, usize>) {
    let n = exempt.get(super::state::RELATIVE_AFTER_SWAP).copied().unwrap_or(0);
    let bad = outside.get(super::state::OUT_KNOWN_ORDER).copied().unwrap_or(0);
    println!("{} {}: equal paths {}; known entries in another relative order {} (must be 0)", section, super::state::RELATIVE_AFTER_SWAP, n, bad);
}

/// The left-out, rows, views, choices, structure and picks sections.
pub fn report_follow(f: &super::follower::FollowCounts) {
    let left: usize = f.left_out.values().sum();
    println!("LEFT OUT tapes the Follower does not read {}; followed {}", left, f.followed);
    for (k, n) in &f.left_out {
        println!("  {:40} {}", k, n);
    }
    println!("LEFT OUT lines the Follower could not place (tapes) {} (must be 0)", f.unplaced);
    println!("ROWS as a doubles view reads them, by kind: engine equal engine_only follower_only");
    for (k, v) in &f.rows {
        let mark = if v.tape_only + v.writer_only > 0 { "  <-" } else { "" };
        println!("  {:24} {:8} {:8} {:6} {:6}{}", k, v.compared, v.equal, v.tape_only, v.writer_only, mark);
    }
    if !f.row_diff.is_empty() {
        println!("  unmatched rows (E engine only, F Follower only), the Pokémon left out:");
        for (k, n) in &f.row_diff {
            println!("    {:60} {}", k, n);
        }
    }
    println!("  engine Hp rows with no line, left out {}; repeated Boost rows made one {}", f.rows_hp_no_line, f.boosts_collapsed);
    println!("  Encore rows whose move came from the record {}", f.encore_filled);
    println!("  steps covered:");
    for (k, n) in &f.covered {
        println!("    {:28} {}", k, n);
    }
    println!("ROWS steps {} equal {}; rows mismatched {} (must be 0)", f.steps_compared, f.steps_rows_equal, f.row_mismatches());
    println!(
        "ROWS Boost stage changes (Pokémon, stat, amount, item; repeats kept) engine {} unmatched {} (must be 0)",
        f.boost_stages, f.boost_stages_differ
    );
    println!("VIEWS seat views compared {} differing {} (must be 0)", f.views_compared, f.views_differ);
    println!("CHOICES by rule: positions fully partly unseen outside not_one");
    let (mut fu, mut pa, mut un) = (0, 0, 0);
    for (k, v) in &f.choices {
        fu += v.fully;
        pa += v.partly;
        un += v.unseen;
        println!("  {:16} {:8} {:8} {:8} {:8} {:6} {:6}", k, v.positions, v.fully, v.partly, v.unseen, v.outside, v.not_one);
    }
    println!("  positions of decisions never played {}", f.never_played_positions);
    println!("CHOICES fully known {} partly known {} unseen {}", fu, pa, un);
    println!("CHOICES tape choice not allowed {} (must be 0); shown but not the only one allowed {} (must be 0)", f.choice_outside(), f.choice_not_one());
    println!("STRUCTURE decisions by kind: engine follower");
    let kinds: std::collections::BTreeSet<&String> = f.engine_kinds.keys().chain(f.follower_kinds.keys()).collect();
    for k in kinds {
        println!("  {:34} {:8} {:8}", k, f.engine_kinds.get(k).copied().unwrap_or(0), f.follower_kinds.get(k).copied().unwrap_or(0));
    }
    println!("  capped tapes (one decision never played) {}", f.capped);
    println!(
        "STRUCTURE kind mismatched {} sides asked mismatched {} step count mismatched {} (must be 0)",
        f.kind_mismatch, f.asked_mismatch, f.count_mismatch
    );
    println!("PICKS sides {} mirrored {} with a member never seen {}", f.pick_sides, f.mirrored, f.sides_unseen_pick);
    println!("PICKS completed members {} equal to the tape's {} (not gated)", f.completed, f.completed_equal);
    println!(
        "PICKS sides where both others came out {}, in the tape's order {} (not gated)",
        f.others_both_seen, f.others_in_tape_order
    );
    println!(
        "PICKS came out but not in the tape's picks {} leads differing {} order not the fixed one {} (must be 0)",
        f.came_out_not_picked, f.leads_wrong, f.order_wrong
    );
}
