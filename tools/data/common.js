// Shared by the data generators: arguments, the Showdown checkout, formats, and the id registry (data/ids.json).
'use strict';
const path = require('path');
const fs = require('fs');
const {execFileSync} = require('child_process');
const crypto = require('crypto');

const REPO = path.join(__dirname, '..', '..');
const DEFAULT_FORMAT = 'gen9championsbssregmd';
const DEFAULT_IDS = path.join(REPO, 'data', 'ids.json');
// The Showdown checkout: SHOWDOWN_DIR, else ~/tools/pokemon-showdown.
const SD = process.env.SHOWDOWN_DIR || path.join(require('os').homedir(), 'tools', 'pokemon-showdown');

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
    // An ability a table species has is a row even when Showdown marks the ability itself nonstandard
    // (Special Order, Reg M-D: "Future" in the base data, legal on Mega Tatsugiri).
    abilities: (() => {
      const held = new Set(dex.species.all().filter(s => !s.isNonstandard)
        .flatMap(s => Object.values(s.abilities).map(toID)));
      return dex.abilities.all().filter(x => !x.isNonstandard || x.id === 'noability' || held.has(x.id)).map(x => x.id);
    })(),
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

// ------------------------------------------------------------------------------------------------ hashes
const sha = (s, n) => crypto.createHash('sha256').update(s).digest('hex').slice(0, n);

// The hash of a generated.rs's tables: every line but the header (the comment, the Showdown commit, the
// format and the hash itself), so the same tables from another checkout or format give the same hash.
const HEADER = /^(\/\/ Generated by |pub const SHOWDOWN_COMMIT|pub const FORMAT|pub const TABLES_HASH)/;
function tablesHash(rs) {
  return sha(rs.replace(/\r\n/g, '\n').split('\n').filter(l => !HEADER.test(l)).join('\n'), 16);
}

// The handler sources of each effect, hashed (a function's toString with its white space collapsed):
// {moves|items|abilities|conditions: {id: {handler: hash}}}, ids with at least one handler. The engine's code
// follows the sources recorded in data/handlers.json; a changed hash means Showdown changed what it does.
const HANDLERS = path.join(REPO, 'data', 'handlers.json');
const HANDLER_TABLES = ['moves', 'items', 'abilities', 'conditions'];
function handlerHashes(obj, pre, out) {
  if (!obj) return;
  for (const k of Object.keys(obj).sort()) {
    if (typeof obj[k] === 'function') out[pre + k] = sha(obj[k].toString().replace(/\s+/g, ' ').trim(), 12);
  }
}
function handlerRecord(dex, ids) {
  const rec = {};
  for (const t of HANDLER_TABLES) {
    rec[t] = {};
    for (const id of [...ids[t]].filter(x => x).sort(byId)) {
      const h = {};
      if (t === 'moves') {
        const m = dex.moves.get(id);
        handlerHashes(m, '', h);
        handlerHashes(m.condition, 'condition.', h);
        (m.secondaries || []).forEach((s, i) => {
          handlerHashes(s, `secondaries[${i}].`, h);
          handlerHashes(s.self, `secondaries[${i}].self.`, h);
        });
        handlerHashes(m.self, 'self.', h);
      } else if (t === 'conditions') {
        const c = dex.conditions.get(id);
        if (c && c.exists) handlerHashes(c, '', h);
      } else {
        const x = (t === 'items' ? dex.items : dex.abilities).get(id);
        handlerHashes(x, '', h);
        handlerHashes(x.condition, 'condition.', h);
      }
      if (Object.keys(h).length) rec[t][id] = h;
    }
  }
  return rec;
}
// "table/id handler" for each handler of an effect in both records whose source differs, was added or was removed.
function handlerChanges(recorded, current) {
  const out = [];
  for (const t of HANDLER_TABLES) {
    const a = (recorded && recorded[t]) || {}, b = current[t] || {};
    for (const id of Object.keys(b).sort(byId)) {
      if (!(id in a)) continue;
      const keys = [...new Set(Object.keys(a[id]).concat(Object.keys(b[id])))].sort(byId);
      for (const k of keys) {
        if (a[id][k] === b[id][k]) continue;
        out.push(`${t}/${id} ${k}${!(k in a[id]) ? ' (added)' : !(k in b[id]) ? ' (removed)' : ''}`);
      }
    }
  }
  return out;
}
function loadHandlers(file) {
  return fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : null;
}
function saveHandlers(file, rec, head) {
  const out = ['{'];
  for (const [k, v] of Object.entries(head)) out.push(`${JSON.stringify(k)}: ${JSON.stringify(v)},`);
  HANDLER_TABLES.forEach((t, ti) => {
    out.push(`${JSON.stringify(t)}: {`);
    out.push(Object.entries(rec[t]).map(([id, h]) => `${JSON.stringify(id)}: ${JSON.stringify(h)}`).join(',\n'));
    out.push('}' + (ti < HANDLER_TABLES.length - 1 ? ',' : ''));
  });
  out.push('}');
  fs.mkdirSync(path.dirname(file), {recursive: true});
  fs.writeFileSync(file, out.join('\n') + '\n');
}

module.exports = {REPO, SD, DEFAULT_FORMAT, DEFAULT_IDS, TABLES, HAS_NONE, parseArgs, showdown, showdownCommit,
  resolveFormat, toID, byId, modIds, loadIds, saveIds, extendIds, useIds, rows, tablesHash, HANDLERS,
  handlerRecord, handlerChanges, loadHandlers, saveHandlers};
