// Shared by the data generators: arguments, the Showdown checkout, formats, and the id registry (data/ids.json).
'use strict';
const path = require('path');
const fs = require('fs');
const {execFileSync} = require('child_process');

const REPO = path.join(__dirname, '..', '..');
const DEFAULT_FORMAT = 'gen9championsbssregmc';
const DEFAULT_IDS = path.join(REPO, 'data', 'ids.json');
const SD = process.env.SHOWDOWN_DIR ||
  'C:\\Users\\user\\Code\\pokemon_champions\\pcsa\\.tools\\vendor\\pokemon-showdown';

// `--name value` options and positional arguments, in any order.
function parseArgs(argv, names) {
  const opts = {}, pos = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const k = a.slice(2);
      if (!names.includes(k)) throw new Error(`unknown option ${a} (known: ${names.map(n => '--' + n).join(' ')})`);
      if (i + 1 >= argv.length) throw new Error(`${a} needs a value`);
      opts[k] = argv[++i];
    } else {
      pos.push(a);
    }
  }
  return {opts, pos};
}

function showdown() {
  return require(path.join(SD, 'dist', 'sim'));
}

function showdownCommit() {
  try {
    return execFileSync('git', ['-C', SD, 'rev-parse', 'HEAD'], {encoding: 'utf8'}).trim();
  } catch (e) {
    throw new Error('cannot read the Showdown commit: ' + e.message);
  }
}

// A Showdown format id to its format object and mod.
function resolveFormat(Dex, id) {
  const f = Dex.formats.get(id);
  if (!f.exists || f.effectType !== 'Format') throw new Error(`unknown Showdown format ${id}`);
  return {id: f.id, name: f.name, mod: f.mod, gameType: f.gameType || 'singles', format: f};
}

const toID = (s) => ('' + (s || '')).toLowerCase().replace(/[^a-z0-9]+/g, '');
const byId = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

// ------------------------------------------------------------------------------------------------ registry
// Rows a mod's tables hold: everything without isNonstandard, plus Struggle and No Ability. Legality under a
// format is separate (data/rulesets/*.json).
const TABLES = ['species', 'moves', 'items', 'abilities'];
function modIds(dex) {
  return {
    species: dex.species.all().filter(s => !s.isNonstandard).map(s => s.id),
    moves: dex.moves.all().filter(m => !m.isNonstandard || m.id === 'struggle').map(m => m.id),
    items: dex.items.all().filter(x => !x.isNonstandard).map(x => x.id),
    abilities: dex.abilities.all().filter(x => !x.isNonstandard || x.id === 'noability').map(x => x.id),
  };
}
// Tables other than species keep id 0 for "none".
const HAS_NONE = {species: false, moves: true, items: true, abilities: true};

const RULE = 'Append-only. A number, once given, always means the same Showdown id: never renumbered, never ' +
  'reused, never removed (an id that stops being legal keeps its number and its table row). New ids are appended ' +
  'at the end of their table, sorted by id among themselves. Legality per regulation is in data/rulesets/.';

// The registry as {table: [showdown id by number]}, or null when the file does not exist.
function loadIds(file) {
  if (!fs.existsSync(file)) return null;
  const j = JSON.parse(fs.readFileSync(file, 'utf8'));
  const reg = {};
  for (const t of TABLES) {
    const list = [];
    for (const [id, n] of Object.entries(j[t] || {})) {
      if (!Number.isInteger(n) || n < 0 || list[n] !== undefined) throw new Error(`${file}: ${t} ${id} -> ${n}`);
      list[n] = id;
    }
    for (let i = 0; i < list.length; i++) if (list[i] === undefined) throw new Error(`${file}: ${t} has no id ${i}`);
    if (HAS_NONE[t] && list[0] !== '') throw new Error(`${file}: ${t} 0 must be ""`);
    reg[t] = list;
  }
  return reg;
}

function saveIds(file, reg) {
  const out = ['{', `"rule": ${JSON.stringify(RULE)},`];
  TABLES.forEach((t, ti) => {
    out.push(`${JSON.stringify(t)}: {`);
    out.push(reg[t].map((id, n) => `${JSON.stringify(id)}: ${n}`).join(',\n'));
    out.push('}' + (ti < TABLES.length - 1 ? ',' : ''));
  });
  out.push('}');
  fs.mkdirSync(path.dirname(file), {recursive: true});
  fs.writeFileSync(file, out.join('\n') + '\n');
}

// Adds the rows of `dex` that the registry lacks (seeding it when null). Returns {reg, appended, changed}.
function extendIds(reg, dex) {
  const ids = modIds(dex);
  const next = {}, appended = {};
  let changed = !reg;
  for (const t of TABLES) {
    const list = reg ? reg[t].slice() : (HAS_NONE[t] ? [''] : []);
    const have = new Set(list);
    const add = ids[t].filter(id => !have.has(id)).sort(byId);
    if (add.length) changed = true;
    appended[t] = reg ? add : [];
    next[t] = list.concat(add);
  }
  return {reg: next, appended, changed};
}

// Loads the registry, adds the format's rows, writes it back when it changed.
function useIds(file, dex) {
  const {reg, appended, changed} = extendIds(loadIds(file), dex);
  if (changed) saveIds(file, reg);
  const n = TABLES.reduce((a, t) => a + appended[t].length, 0);
  if (n) console.error(`${path.basename(file)}: appended ${TABLES.map(t => `${appended[t].length} ${t}`).join(', ')}`);
  return reg;
}

// Showdown objects for a table's rows in registry order; row 0 of the "none" tables is a placeholder.
function rows(dex, reg, t) {
  const get = {species: dex.species, moves: dex.moves, items: dex.items, abilities: dex.abilities}[t];
  return reg[t].map((id, n) => {
    if (HAS_NONE[t] && n === 0) return {id: '', name: '', fake: true};
    const x = get.get(id);
    if (!x.exists || x.id !== id) throw new Error(`${t} ${id} (id ${n}) is not in this mod's data`);
    return x;
  });
}

module.exports = {REPO, SD, DEFAULT_FORMAT, DEFAULT_IDS, TABLES, HAS_NONE, parseArgs, showdown, showdownCommit,
  resolveFormat, toID, byId, modIds, loadIds, saveIds, extendIds, useIds, rows};
