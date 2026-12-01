// Generates data/ (species, moves, natures, SOURCE) from the mod of a Showdown format. Read-only on Showdown.
// Rows: the species and moves of data/ids.json (rows the mod has and the registry lacks are appended to it).
// usage: node tools/data/gen_data.js [out_dir] [--format <showdown format>] [--ids <ids.json>]
//   (Showdown from $SHOWDOWN_DIR)
'use strict';
const path = require('path');
const fs = require('fs');
const C = require('./common');

const {opts, pos} = C.parseArgs(process.argv.slice(2), ['format', 'ids']);
const OUT = pos[0] || path.join(__dirname, '..', '..', 'data');

const {Dex, Battle} = C.showdown();
const FMT = C.resolveFormat(Dex, opts.format || C.DEFAULT_FORMAT);
const FORMAT = FMT.id;
const ch = Dex.mod(FMT.mod);
const reg = C.useIds(opts.ids || C.DEFAULT_IDS, ch);
const toID = C.toID;

// Sorted keys at every level; one top-level entry per line.
function sortDeep(v) {
  if (Array.isArray(v)) return v.map(sortDeep);
  if (v && typeof v === 'object') {
    const o = {};
    for (const k of Object.keys(v).sort()) o[k] = sortDeep(v[k]);
    return o;
  }
  return v;
}
function write(name, obj) {
  const s = sortDeep(obj);
  const lines = Object.keys(s).map((k) => `${JSON.stringify(k)}: ${JSON.stringify(s[k])}`);
  fs.writeFileSync(path.join(OUT, name), '{\n' + lines.join(',\n') + '\n}\n');
  return lines.length;
}

fs.mkdirSync(OUT, {recursive: true});

// Species: the registry's rows (for M-C the 392 ids without isNonstandard).
const species = {};
const tableSpecies = C.rows(ch, reg, 'species');
let kept = tableSpecies.filter((s) => s.isNonstandard).length;
for (const s of tableSpecies) {
  const abilities = {};
  for (const slot of Object.keys(s.abilities)) abilities[slot] = toID(s.abilities[slot]);
  const e = {
    name: s.name,
    baseSpecies: toID(s.baseSpecies),
    forme: s.forme || '',
    types: s.types.map(toID),
    baseStats: {...s.baseStats},
    abilities,
    weightkg: s.weightkg,
    isMega: !!s.isMega,
  };
  if (s.isMega) {
    e.megaStone = toID(s.requiredItem);
    e.megaFrom = toID(s.changesFrom || s.baseSpecies);
  }
  species[s.id] = e;
}
// Base species: the stones that Mega Evolve it, stone -> Mega id.
for (const id of Object.keys(species)) {
  const e = species[id];
  if (!e.isMega) continue;
  const base = species[e.megaFrom];
  if (!base) throw new Error(`mega ${id} without legal base ${e.megaFrom}`);
  (base.megas = base.megas || {})[e.megaStone] = id;
}

// Moves: base PP after the mod's cap and max PP from the format's calculatePP.
const battle = new Battle({formatid: FORMAT});
const moves = {};
for (const m of C.rows(ch, reg, 'moves')) {
  if (m.fake) continue;
  if (m.isNonstandard) kept++;
  const ppUps = m.noPPBoosts || m.id === 'trumpcard' ? 0 : 3; // as sim/pokemon.ts
  const maxpp = battle.calculatePP(battle.dex.moves.get(m.id), ppUps);
  moves[m.id] = {name: m.name, pp: m.pp, maxpp, noPPBoosts: !!m.noPPBoosts};
}
battle.destroy();

const natures = {};
for (const n of ch.natures.all()) natures[n.id] = {name: n.name, plus: n.plus || '', minus: n.minus || ''};

const commit = C.showdownCommit();
const counts = {
  species: write('species.json', species),
  moves: write('moves.json', moves),
  natures: write('natures.json', natures),
};
write('SOURCE.json', {
  showdown: {repository: 'https://github.com/smogon/pokemon-showdown', commit, mod: FMT.mod, format: FORMAT},
  generator: 'tools/data/gen_data.js',
  legality: `species and moves without isNonstandard in Dex.mod("${FMT.mod}")` +
    (kept ? `, plus ${kept} earlier rows kept by data/ids.json` : ''),
  counts,
});
console.log(JSON.stringify(counts));
