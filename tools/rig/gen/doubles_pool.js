// Showdown side of tools/rig/gen/doubles_teams.py, for format gen9championsvgc2026regmd (--format for another, such
// as the singles gen9championsbssregmd).
//   node doubles_pool.js data       -> JSON on stdout: legal species (abilities, legal move pool, stones), items,
//                                      moves and abilities that matter in doubles (from Showdown's data), natures
//   node doubles_pool.js validate   -> reads a JSON list of teams on stdin, writes a list of problems (null = legal)
// The legal species, items and moves come from the CG ruleset file of the format (data/rulesets/*.json whose
// "format" is it, or --ruleset <path>); with none, from tools/rig/data/stage5.json (Reg M-C, how the 300-team pool
// of tools/rig/data/doubles/teams.json was made). Each species' moves are those Showdown's validator lets it learn.
// SHOWDOWN_DIR names the Showdown checkout, as for the oracle.
'use strict';
const fs = require('fs');
const path = require('path');
const {SIM} = require('../../showdown-oracle/oracle');
const {Dex} = require(path.join(SIM, 'dex'));
const {TeamValidator} = require(path.join(SIM, 'team-validator'));

// `--format <showdown format>` anywhere in the arguments, taken out of them
function takeFormat(argv, dflt, flag = '--format') {
  const i = argv.indexOf(flag);
  if (i < 0) return dflt;
  if (i + 1 >= argv.length) throw new Error(`${flag} needs a value`);
  return argv.splice(i, 2)[1];
}
const ARGS = process.argv.slice(2);
const FORMAT = takeFormat(ARGS, 'gen9championsvgc2026regmd');
const REPO = path.resolve(__dirname, '..', '..', '..');
// the CG ruleset file of FORMAT, or null
function rulesetFile() {
  const given = takeFormat(ARGS, null, '--ruleset');
  if (given) return path.resolve(given);
  const dir = path.join(REPO, 'data', 'rulesets');
  for (const f of fs.readdirSync(dir).filter(f => f.endsWith('.json')).sort()) {
    if (JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8')).format === FORMAT) return path.join(dir, f);
  }
  return null;
}
const RULESET = rulesetFile();
const dex = Dex.forFormat(FORMAT);
const validator = TeamValidator.get(FORMAT);
const toID = s => String(s || '').toLowerCase().replace(/[^a-z0-9]/g, '');

// target types that only mean something with two Pokemon a side
const DOUBLES_TARGETS = new Set(['allAdjacent', 'allAdjacentFoes', 'adjacentAlly', 'adjacentAllyOrSelf', 'allies',
  'allySide', 'randomNormal']);
// handler code that reads allies, several foes, redirection, the turn order or spread hits
const DOUBLES_CODE = /\b(allies|adjacentAllies|alliesAndSelf|adjacentFoes|foes|isAlly|isAdjacent)\(|RedirectTarget|prioritizeAction|willMove\(|swapPosition|spreadHit|smartTarget|helpinghand|getAllActive\(/;
const DOUBLES_HANDLER = /^on(Ally|Foe|Any)/;
// named on top of the data rule (the coordinator's list); kept only when legal
const NAMED_MOVES = ['followme', 'ragepowder', 'spotlight', 'wideguard', 'quickguard', 'helpinghand', 'allyswitch',
  'afteryou', 'quash', 'instruct', 'coaching', 'dragoncheer', 'aromaticmist', 'decorate', 'lifedew', 'howl',
  'healpulse', 'pollenpuff', 'magneticflux', 'acupressure', 'tailwind', 'trickroom', 'fakeout', 'dragondarts'];
const NAMED_ABILITIES = ['friendguard', 'telepathy', 'plus', 'minus', 'symbiosis', 'lightningrod', 'stormdrain',
  'healer', 'hospitality', 'steelyspirit', 'curiousmedicine', 'queenlymajesty', 'dazzling', 'armortail',
  'aromaveil', 'sweetveil', 'pastelveil', 'flowerveil', 'receiver', 'powerofalchemy', 'guarddog', 'stalwart',
  'propellertail', 'intimidate', 'parentalbond', 'seedsower', 'electromorphosis', 'supersweetsyrup', 'battery',
  'powerspot', 'commander', 'costar', 'victorystar', 'dancer'];

function code(obj, depth = 0) {
  if (!obj || depth > 1) return '';
  let out = '';
  for (const [k, v] of Object.entries(obj)) {
    if (typeof v === 'function') out += `${k}:${v.toString()}\n`;
    else if (k === 'condition' && v && typeof v === 'object') out += code(v, depth + 1);
  }
  return out;
}

function handlerNames(obj) {
  const out = [];
  for (const [k, v] of Object.entries(obj || {})) if (typeof v === 'function') out.push(k);
  if (obj && obj.condition) out.push(...handlerNames(obj.condition));
  return out;
}

function moveWhy(m) {
  const why = [];
  if (DOUBLES_TARGETS.has(m.target)) why.push(`target ${m.target}`);
  if (DOUBLES_CODE.test(code(m))) why.push('code');
  if (m.smartTarget) why.push('smartTarget');
  if (NAMED_MOVES.includes(m.id)) why.push('named');
  return why;
}

function abilityWhy(a) {
  const why = [];
  if (DOUBLES_CODE.test(code(a))) why.push('code');
  if (handlerNames(a).some(h => DOUBLES_HANDLER.test(h))) why.push('ally/foe/any handler');
  if (NAMED_ABILITIES.includes(a.id)) why.push('named');
  return why;
}

// the legal sets in stage5.json's shape (species without Megas and battle-only forms, each with its legal
// abilities and the stones for it; items without stones; moves) from a CG ruleset file
function fromRuleset(file) {
  const r = JSON.parse(fs.readFileSync(file, 'utf8'));
  const ids = JSON.parse(fs.readFileSync(path.join(REPO, 'data', 'ids.json'), 'utf8'));
  const names = {};
  for (const t of ['species', 'moves', 'items', 'abilities']) {
    names[t] = {};
    for (const [k, v] of Object.entries(ids[t])) names[t][v] = k;
  }
  const legalAbilities = new Set(r.legal.abilities.map(i => names.abilities[i]));
  const species = [];
  for (const i of r.legal.team_species) {
    const sp = dex.species.get(names.species[i]);
    if (!sp.exists || sp.isMega || sp.battleOnly || sp.requiredItem || sp.requiredItems) continue;
    const abilities = [...new Set(Object.values(sp.abilities).map(toID))].filter(a => legalAbilities.has(a));
    species.push({species: sp.name, id: sp.id, gender: sp.gender || '', abilities, stones: []});
  }
  const byName = new Map(species.map(s => [s.species, s]));
  const items = [];
  for (const i of r.legal.items) {
    const it = dex.items.get(names.items[i]);
    if (!it.exists) continue;
    if (!it.megaStone) { items.push(it.name); continue; }
    for (const from of Object.keys(it.megaStone)) {
      const s = byName.get(from);
      if (s) s.stones.push(it.name);
    }
  }
  const moves = r.legal.moves.map(i => names.moves[i]).filter(m => m && m !== 'struggle');
  const source = path.relative(REPO, file).split(path.sep).join('/');
  return {species, items: items.sort(), moves: moves.sort(), source};
}

function data() {
  const stage5 = RULESET ? fromRuleset(RULESET) :
    JSON.parse(fs.readFileSync(path.join(REPO, 'tools', 'rig', 'data', 'stage5.json'), 'utf8'));
  const legalMoves = new Set(stage5.moves);
  const species = [];
  const abilityIds = new Set();
  for (const sp0 of stage5.species) {
    const sp = dex.species.get(sp0.id);
    const pool = [];
    for (const id of dex.species.getMovePool(sp.id)) {
      if (!legalMoves.has(id)) continue;
      const m = dex.moves.get(id);
      if (validator.checkCanLearn(m, sp) === null) pool.push(id);
    }
    const megaAbilities = [];
    for (const st of sp0.stones) {
      const it = dex.items.get(st);
      const forms = typeof it.megaStone === 'string' ? [it.megaStone] : Object.values(it.megaStone || {});
      for (const f of forms) {
        const ms = dex.species.get(f);
        if (ms.exists) megaAbilities.push(...Object.values(ms.abilities).map(toID));
      }
    }
    sp0.abilities.forEach(a => abilityIds.add(a));
    megaAbilities.forEach(a => abilityIds.add(a));
    species.push({species: sp.name, id: sp.id, num: sp.num, gender: sp.gender || '', abilities: sp0.abilities, stones: sp0.stones,
      megaAbilities: [...new Set(megaAbilities)], moves: pool.sort()});
  }
  const moves = {};
  for (const id of legalMoves) {
    const m = dex.moves.get(id);
    moves[id] = {name: m.name, target: m.target, category: m.category, basePower: m.basePower, priority: m.priority,
      why: moveWhy(m)};
  }
  const abilities = {};
  for (const id of abilityIds) {
    const a = dex.abilities.get(id);
    abilities[id] = {name: a.name, why: abilityWhy(a)};
  }
  const natures = dex.natures.all().map(n => n.name);
  return {format: FORMAT, legal_from: stage5.source || 'tools/rig/data/stage5.json', species, items: stage5.items,
    moves, abilities, natures};
}

const mode = ARGS[0];
if (mode === 'data') {
  process.stdout.write(JSON.stringify(data()));
} else if (mode === 'validate') {
  const teams = JSON.parse(fs.readFileSync(0, 'utf8'));
  process.stdout.write(JSON.stringify(teams.map(t => validator.validateTeam(JSON.parse(JSON.stringify(t))))));
} else {
  console.error('usage: node doubles_pool.js data|validate [--format <showdown format>] [--ruleset <CG ruleset file>]');
  process.exit(2);
}
