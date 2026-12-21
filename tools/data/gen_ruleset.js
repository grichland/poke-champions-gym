// Writes data/rulesets/<name>.json for a Showdown format: game type, team and bring sizes, level, clauses, timer,
// the legal species, moves, items and abilities as ids of data/ids.json, learnsets, and the table fields this
// format's mod changes against the base format's mod (overrides), the hash of the base tables (`tables_hash`, the
// engine refuses a file made against other tables) and the handlers whose Showdown source differs from the record
// the engine follows (`changed_handlers`, data/handlers.json). Showdown's rule table and team validator are the
// source; a rule this script does not know stops it.
// usage: node tools/data/gen_ruleset.js [--format <showdown format>] [--name <name>] [--ids <ids.json>]
//   [--out-dir <dir>] [--base-format <showdown format>]   (Showdown from $SHOWDOWN_DIR)
'use strict';
const path = require('path');
const fs = require('fs');
const os = require('os');
const {execFileSync} = require('child_process');
const C = require('./common');

const {opts} = C.parseArgs(process.argv.slice(2), ['format', 'name', 'ids', 'out-dir', 'base-format']);
const IDS = opts.ids || C.DEFAULT_IDS;
const OUT_DIR = opts['out-dir'] || path.join(C.REPO, 'data', 'rulesets');
const {Dex, TeamValidator} = C.showdown();
const FMT = C.resolveFormat(Dex, opts.format || C.DEFAULT_FORMAT);
const BASE = C.resolveFormat(Dex, opts['base-format'] || C.DEFAULT_FORMAT);

function defaultName() {
  const m = /(reg[a-z]+)$/.exec(FMT.id);
  if (!m) throw new Error(`no regulation in ${FMT.id}: pass --name`);
  return `${m[1]}-${FMT.gameType}`;
}
const NAME = opts.name || defaultName();

// ------------------------------------------------------------------------------------------------ registry
// Every row either mod has gets a number (the format's mod first). New numbers mean the tables are stale.
let reg = C.loadIds(IDS);
let grew = false;
for (const mod of [FMT.mod, BASE.mod]) {
  const r = C.extendIds(reg, Dex.mod(mod));
  if (r.changed) {
    grew = grew || !!reg;
    reg = r.reg;
    C.saveIds(IDS, reg);
  }
}
if (grew) console.error(`${IDS} grew: regenerate the tables (gen_sim_data.js, gen_data.js) before using this ruleset`);
const num = {};
for (const t of C.TABLES) num[t] = new Map(reg[t].map((id, n) => [id, n]));
const idOf = (t, id) => {
  const n = num[t].get(id);
  if (n === undefined) throw new Error(`${t} ${id} has no id`);
  return n;
};

// ------------------------------------------------------------------------------------------------ rule table
const rt = Dex.formats.getRuleTable(FMT.format);
const vr = (k) => rt.valueRules.get(k);
// Rules that only group other rules, and rules mapped to fields below.
const CONTAINERS = new Set(['flatrules', 'vgctimer', 'standardag', 'standard', 'standarddoubles', 'obtainable']);
const MAPPED = new Set(['obtainablemoves', 'obtainableabilities', 'obtainableformes', 'obtainablemisc', 'evlimit',
  'teampreview', 'speciesclause', 'nicknameclause', 'itemclause', 'adjustlevel', 'adjustleveldown', 'pickedteamsize',
  'minteamsize', 'maxteamsize', 'maxmovecount', 'minlevel', 'maxlevel', 'defaultlevel', 'cancelmod', 'openteamsheets',
  'forceopenteamsheets', 'timerstarting', 'timergrace', 'timeraddperturn', 'timermaxperturn', 'timermaxfirstturn',
  'timeoutautochoose', 'timeraccelerate', 'dctimer', 'dctimerbank', 'bestof', 'sleepclausemod', 'freezeclausemod',
  'ohkoclause', 'evasionclause', 'evasionmovesclause', 'evasionabilitiesclause', 'evasionitemsclause',
  'sleepmovesclause', 'gravitysleepclause', 'endlessbattleclause', 'speciesreveal', 'accuracymovesclause',
  'batonpassclause', 'onebossclause', 'dynamaxclause', 'terastalclause', 'zmoveclause', 'megarayquazaclause']);
const rules = [];
const bans = [];
for (const [k, source] of rt.entries()) {
  rules.push({rule: k, source: source || FMT.name});
  if (/^[-+*]/.test(k)) {
    bans.push(k);
    continue;
  }
  if (!CONTAINERS.has(k) && !MAPPED.has(k)) throw new Error(`rule ${k} (from ${source || FMT.name}) is not mapped in gen_ruleset.js`);
}
const has = (k) => rt.has(k);
const clauses = {
  species_clause: has('speciesclause'),
  item_clause: has('itemclause') ? Number(vr('itemclause') || 1) : null,
  nickname_clause: has('nicknameclause'),
  team_preview: has('teampreview'),
  open_team_sheets: has('openteamsheets') || has('forceopenteamsheets'),
  cancel_mod: has('cancelmod'),
  duplicate_moves: !has('obtainablemisc'),
  sleep_clause_mod: has('sleepclausemod'),
  freeze_clause_mod: has('freezeclausemod'),
  ohko_clause: has('ohkoclause'),
  evasion_clause: has('evasionclause'),
  evasion_moves_clause: has('evasionmovesclause'),
  sleep_moves_clause: has('sleepmovesclause'),
  gravity_sleep_clause: has('gravitysleepclause'),
  endless_battle_clause: has('endlessbattleclause'),
  obtainable: {moves: has('obtainablemoves'), abilities: has('obtainableabilities'), formes: has('obtainableformes'),
    misc: has('obtainablemisc')},
  best_of: vr('bestof') ? Number(vr('bestof')) : null,
};
const timer = rt.timer ? rt.timer[0] : null;

// ------------------------------------------------------------------------------------------------ legality
const v = TeamValidator.get(FMT.id);
const dex = v.dex;
const probe = () => ({name: 'x', species: 'x', item: '', ability: '', moves: [], evs: {}, ivs: {}, level: 50});
const inTable = (t, id) => num[t].has(id);
const items = dex.items.all().filter(x => inTable('items', x.id) && v.checkItem(probe(), x, {}) === null);
const itemOk = new Set(items.map(x => x.id));
const moves = dex.moves.all().filter(m => inTable('moves', m.id) && v.checkMove(probe(), m, {}) === null);
const abilities = dex.abilities.all().filter(x => inTable('abilities', x.id) && v.checkAbility(probe(), x, {}) === null);
const tableSpecies = dex.species.all().filter(s => inTable('species', s.id));
const teamSpecies = tableSpecies.filter(s => !s.battleOnly && v.checkSpecies(probe(), s, s, {}) === null);
const teamOk = new Set(teamSpecies.map(s => s.id));
const megaAllowed = !rt.check('tag:mega');
// A battle-only form (Mega, other in-battle forms) is legal when a legal team species reaches it, with its
// required item legal.
const battleForms = tableSpecies.filter(s => s.battleOnly).filter(s => {
  if (s.isMega && !megaAllowed) return false;
  const req = [].concat(s.requiredItems || s.requiredItem || []).map(C.toID);
  if (req.length && !req.some(i => itemOk.has(i))) return false;
  return [].concat(s.battleOnly).some(b => {
    const base = dex.species.get(b);
    return teamOk.has(base.id) && v.checkSpecies(probe(), base, s, {}) === null;
  });
});
const sortN = (a) => a.slice().sort((x, y) => x - y);
const legal = {
  species: sortN(teamSpecies.concat(battleForms).map(s => idOf('species', s.id))),
  team_species: sortN(teamSpecies.map(s => idOf('species', s.id))),
  moves: sortN(moves.map(m => idOf('moves', m.id))),
  items: sortN(items.map(x => idOf('items', x.id))),
  abilities: sortN(abilities.map(x => idOf('abilities', x.id))),
};
// Team species that must hold a given item (Ogerpon masks and the like).
const requiredItem = {};
for (const s of teamSpecies) {
  const req = [].concat(s.requiredItems || s.requiredItem || []).map(C.toID).filter(i => inTable('items', i));
  if (req.length) requiredItem[idOf('species', s.id)] = sortN(req.map(i => idOf('items', i)));
}

// Learnsets: Showdown's checkCanLearn for every legal team species and legal move.
const learn = {};
let learnPairs = 0;
for (const s of teamSpecies) {
  const list = [];
  for (const m of moves) {
    const set = {name: 'x', species: s.name, moves: [m.name], ability: '', item: '', level: 50, evs: {}, ivs: {}};
    if (!v.checkCanLearn(m, s, v.allSources(s), set)) list.push(idOf('moves', m.id));
  }
  learnPairs += list.length;
  learn[idOf('species', s.id)] = sortN(list);
}

// ------------------------------------------------------------------------------------------------ overrides
// Both mods' engine tables, generated with the same registry; every field that differs is an override.
function tables(fmt) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'cg-ruleset-'));
  try {
    execFileSync(process.execPath, [path.join(__dirname, 'gen_sim_data.js'), '--format', fmt, '--ids', IDS,
      '--out', dir], {stdio: ['ignore', 'ignore', 'inherit']});
    return {rs: fs.readFileSync(path.join(dir, 'engine', 'src', 'sim', 'data', 'generated.rs'), 'utf8'),
      handlers: C.loadHandlers(path.join(dir, 'data', 'handlers.json'))};
  } finally {
    fs.rmSync(dir, {recursive: true, force: true});
  }
}
// Top-level `key: value` pairs of one `Name { ... },` row.
function fields(row) {
  const inner = row.trim().replace(/^\w+ \{ /, '').replace(/ \},$/, '');
  const out = new Map();
  let depth = 0, str = false, start = 0;
  const push = (s) => {
    const i = s.indexOf(': ');
    out.set(s.slice(0, i).trim(), s.slice(i + 2).trim());
  };
  for (let i = 0; i < inner.length; i++) {
    const ch = inner[i];
    if (str) {
      if (ch === '\\') i++;
      else if (ch === '"') str = false;
    } else if (ch === '"') str = true;
    else if ('([{'.includes(ch)) depth++;
    else if (')]}'.includes(ch)) depth--;
    else if (ch === ',' && depth === 0) {
      push(inner.slice(start, i));
      start = i + 1;
    }
  }
  if (inner.slice(start).trim()) push(inner.slice(start));
  return out;
}
function table(rs, name) {
  const body = rs.split(`pub static ${name}:`)[1];
  if (!body) throw new Error('no table ' + name);
  return body.split('\n];')[0].split('\n').slice(1);
}
function literal(s) {
  if (/^-?\d+(\.\d+)?$/.test(s)) return Number(s);
  if (s === 'true' || s === 'false') return s === 'true';
  if (/^"(?:[^"\\]|\\.)*"$/.test(s)) return JSON.parse(s);
  if (/^flag::/.test(s)) return s.split(' | ').sort().join(' | ');
  return s;
}
const overrides = [];
const structure = [];
let baseCommitted = false;
let tablesHash = '';
let changedHandlers = [];
{
  const base = tables(BASE.id), fmt = tables(FMT.id);
  const baseRs = base.rs, fmtRs = fmt.rs;
  tablesHash = C.tablesHash(baseRs);
  // handlers whose Showdown source differs from what the engine follows (the record, else the base mod's)
  changedHandlers = C.handlerChanges(C.loadHandlers(C.HANDLERS) || base.handlers, fmt.handlers);
  const committed = path.join(C.REPO, 'engine', 'src', 'sim', 'data', 'generated.rs');
  baseCommitted = fs.existsSync(committed) && fs.readFileSync(committed, 'utf8') === baseRs;
  const rowTables = {species: 'SPECIES', moves: 'MOVES', items: 'ITEMS', abilities: 'ABILITIES'};
  for (const [t, name] of Object.entries(rowTables)) {
    const a = table(baseRs, name), b = table(fmtRs, name);
    if (a.length !== b.length) throw new Error(`${name}: ${a.length} rows in the base, ${b.length} here`);
    for (let n = 0; n < a.length; n++) {
      if (a[n] === b[n]) continue;
      const fa = fields(a[n]), fb = fields(b[n]);
      for (const [k, va] of fa) {
        const vb = fb.get(k);
        if (literal(va) === literal(vb)) continue;
        overrides.push({table: t, id: n, key: reg[t][n], field: k, base: literal(va), value: literal(vb)});
      }
    }
  }
  // conditions by id; natures and the type chart as wholes
  const conds = (rs) => new Map(table(rs, 'CONDITIONS').map(r => [fields(r).get('id'), r]));
  const ca = conds(baseRs), cb = conds(fmtRs);
  for (const [id, ra] of ca) {
    const rb = cb.get(id);
    if (rb === undefined) {
      structure.push(`condition ${JSON.parse(id)} only in the base`);
      continue;
    }
    if (ra === rb) continue;
    const fa = fields(ra), fb = fields(rb);
    for (const [k, va] of fa) {
      if (literal(va) !== literal(fb.get(k))) {
        overrides.push({table: 'conditions', id: null, key: JSON.parse(id), field: k, base: literal(va), value: literal(fb.get(k))});
      }
    }
  }
  for (const id of cb.keys()) if (!ca.has(id)) structure.push(`condition ${JSON.parse(id)} only in this mod`);
  for (const name of ['NATURES', 'TYPE_CHART']) {
    if (table(baseRs, name).join('\n') !== table(fmtRs, name).join('\n')) structure.push(`${name} differs`);
  }
  const flagNames = (rs) => (/pub const NAMES: \[&str; \d+\] = \[(.*)\];/.exec(rs) || [])[1];
  if (flagNames(baseRs) !== flagNames(fmtRs)) structure.push('move flag set differs');
}

// ------------------------------------------------------------------------------------------------ write
const out = {
  name: NAME,
  format: FMT.id,
  format_name: FMT.name,
  mod: FMT.mod,
  showdown_commit: C.showdownCommit(),
  generator: 'tools/data/gen_ruleset.js',
  ids: 'data/ids.json',
  tables_hash: tablesHash,
  game_type: FMT.gameType,
  active_per_side: {singles: 1, doubles: 2, triples: 3}[FMT.gameType],
  team: {min: rt.minTeamSize, max: rt.maxTeamSize, bring: rt.pickedTeamSize || rt.maxTeamSize, max_moves: rt.maxMoveCount},
  level: {adjust_level: rt.adjustLevel, adjust_level_down: rt.adjustLevelDown, min: rt.minLevel, max: rt.maxLevel,
    default: rt.defaultLevel},
  // champions mods: Stat Points instead of EVs, at most 32 per stat, all IVs 31 (sim/team-validator.ts validateStats)
  stat_points: {total: rt.evLimit, per_stat: FMT.mod.startsWith('champions') ? 32 : null,
    ivs: FMT.mod.startsWith('champions') ? 31 : null},
  clauses,
  // one Mega Evolution per side: sim/battle-actions.ts runMegaEvo clears canMegaEvo for the whole side
  mega: {allowed: megaAllowed, per_side: 1},
  // sim/pokemon.ts and sim/team-validator.ts skip Tera in champions mods
  terastal: !FMT.mod.startsWith('champions'),
  bans,
  timer,
  rules,
  counts: {species: legal.species.length, team_species: legal.team_species.length,
    megas: battleForms.filter(s => s.isMega).length, moves: legal.moves.length, items: legal.items.length,
    abilities: legal.abilities.length, learnset_pairs: learnPairs, overrides: overrides.length},
  legal,
  required_item: requiredItem,
  learnsets: {
    source: `Showdown TeamValidator.checkCanLearn under ${FMT.id}, for each legal team species and legal move`,
    by_species: learn,
  },
  overrides_base: {format: BASE.id, mod: BASE.mod, tables_match_committed: baseCommitted},
  overrides,
  structure_differences: structure,
  changed_handlers: changedHandlers,
};

function fmt(v, depth) {
  const pad = '  '.repeat(depth + 1), end = '  '.repeat(depth);
  if (Array.isArray(v)) {
    if (!v.length || v.every(x => x === null || typeof x !== 'object')) return JSON.stringify(v);
    return '[\n' + v.map(x => pad + JSON.stringify(x)).join(',\n') + '\n' + end + ']';
  }
  if (v && typeof v === 'object' && depth < 3 && Object.keys(v).length) {
    return '{\n' + Object.entries(v).map(([k, x]) => `${pad}${JSON.stringify(k)}: ${fmt(x, depth + 1)}`).join(',\n') +
      '\n' + end + '}';
  }
  return JSON.stringify(v);
}
fs.mkdirSync(OUT_DIR, {recursive: true});
const file = path.join(OUT_DIR, NAME + '.json');
fs.writeFileSync(file, fmt(out, 0) + '\n');
for (const c of changedHandlers) console.error('changed handler: ' + c);
console.log(JSON.stringify({ruleset: NAME, ...out.counts, structure: structure.length, changed_handlers: changedHandlers.length}));
