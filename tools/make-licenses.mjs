// Rassemble les textes de licence des crates Rust et des paquets npm livrés dans les binaires.
// Usage : node tools/make-licenses.mjs <fichier de sortie>   (appelé par make-dist.ps1)
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';

const Root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const Out = process.argv[2];
if (!Out) throw new Error('fichier de sortie manquant');

// LICENSE, LICENCE, COPYING, NOTICE, UNLICENSE, avec ou sans suffixe
const LicenseName = /^(licen[sc]e|copying|notice|unlicense)/i;
function Texts(Dir) {
  return fs.readdirSync(Dir, { withFileTypes: true })
    .filter(E => E.isFile() && LicenseName.test(E.name))
    .map(E => fs.readFileSync(path.join(Dir, E.name), 'utf8').replace(/\r\n/g, '\n').trim());
}

const Components = [];

// crates liées dans kanto.exe : dépendances normales (ni build ni dev) pour Windows x64
const Meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc'],
  { cwd: Root, encoding: 'utf8', maxBuffer: 1 << 28 }));
const Packages = new Map(Meta.packages.map(P => [P.id, P]));
const Nodes = new Map(Meta.resolve.nodes.map(N => [N.id, N]));
const Seen = new Set();
const Queue = [...Meta.workspace_members];
while (Queue.length) {
  const Id = Queue.pop();
  if (Seen.has(Id)) continue;
  Seen.add(Id);
  for (const D of Nodes.get(Id).deps) if (D.dep_kinds.some(K => K.kind === null)) Queue.push(D.pkg);
}
for (const Id of Seen) {
  if (Meta.workspace_members.includes(Id)) continue;
  const P = Packages.get(Id);
  Components.push({ Name: P.name, Version: P.version, License: P.license ?? 'voir texte', Source: P.repository ?? `https://crates.io/crates/${P.name}`,
    Authors: P.authors, Texts: Texts(path.dirname(P.manifest_path)) });
}

// paquets npm embarqués dans l'interface : dependencies et leurs dépendances (pas les outils de build)
const Modules = path.join(Root, 'app', 'node_modules');
const Npm = Object.keys(JSON.parse(fs.readFileSync(path.join(Root, 'app', 'package.json'), 'utf8')).dependencies);
const NpmSeen = new Set();
while (Npm.length) {
  const Name = Npm.pop();
  if (NpmSeen.has(Name)) continue;
  NpmSeen.add(Name);
  const Dir = path.join(Modules, Name);
  const P = JSON.parse(fs.readFileSync(path.join(Dir, 'package.json'), 'utf8'));
  Npm.push(...Object.keys(P.dependencies ?? {}));
  Components.push({ Name, Version: P.version, License: P.license, Source: `https://www.npmjs.com/package/${Name}`,
    Authors: P.author ? [P.author.name ?? P.author] : [], Texts: Texts(Dir) });
}

Components.sort((A, B) => A.Name.localeCompare(B.Name) || A.Version.localeCompare(B.Version));

// textes identiques regroupés ; les composants sans fichier de licence sont listés à part avec leurs auteurs
const Groups = new Map();
for (const C of Components) for (const T of C.Texts) {
  const Key = T.replace(/\s+/g, ' ');
  if (!Groups.has(Key)) Groups.set(Key, { Text: T, Users: [] });
  Groups.get(Key).Users.push(`${C.Name} ${C.Version}`);
}
const Line = '='.repeat(78);
const Bare = Components.filter(C => C.Texts.length === 0);
// texte de référence (SPDX) des licences déclarées par ces composants ; en cas de choix « A OR B », la première connue
const Standard = fs.readdirSync(path.join(Root, 'tools', 'licenses')).map(F => F.replace(/\.txt$/, ''));
const Needed = new Set(Bare.map(C => {
  const Id = String(C.License).split(/[^A-Za-z0-9.-]+/).find(X => Standard.includes(X));
  if (!Id) throw new Error(`texte de licence absent pour ${C.Name} (${C.License}) : l'ajouter dans tools/licenses`);
  return Id;
}));
const Body = [
  'Licences des composants tiers livrés avec Kanto (fichier généré par tools/make-licenses.mjs).',
  'Les composants sous MPL-2.0 sont utilisés sans modification ; leur code source est disponible à l\'adresse indiquée.',
  '', Line, 'COMPOSANTS', Line,
  ...Components.map(C => `${C.Name} ${C.Version} | ${C.License} | ${C.Source}`),
  '', Line, 'SANS FICHIER DE LICENCE DANS LE PAQUET (licence SPDX déclarée ci-dessus, texte standard ci-dessous)', Line,
  ...Bare.map(C => `${C.Name} ${C.Version} | ${C.License} | auteurs : ${C.Authors.join(', ') || 'voir la source'}`),
  ...[...Needed].flatMap(Id => ['', Line, `Texte standard ${Id}`, Line, fs.readFileSync(path.join(Root, 'tools', 'licenses', `${Id}.txt`), 'utf8').trim()]),
  ...[...Groups.values()].flatMap(G => ['', Line, G.Users.join(', '), Line, G.Text]),
  ''
];
fs.writeFileSync(Out, Body.join('\r\n').replace(/\r?\n/g, '\r\n'), 'utf8');
console.log(`${Components.length} composants, ${Groups.size} textes, ${Bare.length} sans fichier de licence : ${Bare.map(C => `${C.Name} (${C.License})`).join(', ')}`);
