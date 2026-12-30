#!/usr/bin/env python3
"""The third-party licences of what is published.

  scripts/licenses.py          writes packages/oversight/THIRD_PARTY_LICENSES.txt: the crates inside the binaries
  scripts/licenses.py check    fails if that file is not the one of Cargo.lock, if a package lacks its LICENSE, or if a logo does not
                               say where it comes from in packages/oversight/THIRD_PARTY_NOTICES.md
"""
import json, re, subprocess, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUST = ROOT / 'packages/oversight'
OUT = RUST / 'THIRD_PARTY_LICENSES.txt'
# every copy of LICENSE that goes in an image, a package or an app
COPIES = ['packages/oversight/LICENSE', 'packages/ui/LICENSE', 'packages/ide/public/LICENSE.txt']
TEXT = re.compile(r'^(licen[sc]e|copying|copyright|notice|unlicense)([-_.].*)?$', re.I)
CODE = {'.rs', '.c', '.h', '.py', '.go', '.pl', '.sh', '.toml', '.json', '.yml', '.yaml', '.html'}
# where there is a choice (`MIT OR Apache-2.0 OR LGPL-2.1-or-later`), the permissive one is taken
SKIP = re.compile(r'gpl', re.I)


def packages():
    """The external crates compiled into the binaries, on any platform; λORM, of the same author and licence, apart."""
    meta = json.loads(subprocess.check_output(['cargo', 'metadata', '--format-version', '1', '--locked'], cwd=RUST))
    by_id = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    pending, seen = list(meta['workspace_members']), set()
    while pending:
        i = pending.pop()
        if i in seen: continue
        seen.add(i)
        for d in nodes[i]['deps']:
            if any(k['kind'] != 'dev' for k in d['dep_kinds']): pending.append(d['pkg'])
    return sorted((by_id[i] for i in seen if by_id[i]['source'] and by_id[i]['license'] != 'Elastic-2.0'), key=lambda p: (p['name'], p['version']))


def texts(package):
    """The licence texts of a crate, those of the C code it carries included."""
    root = Path(package['manifest_path']).parent
    for f in sorted(root.rglob('*')):
        if not f.is_file() or not TEXT.match(f.name) or f.suffix.lower() in CODE: continue
        text = f.read_text('utf8', 'replace').replace('\r\n', '\n').strip('\n')
        if SKIP.search(f.name) or re.match(r'\s*GNU (LESSER |LIBRARY )?GENERAL PUBLIC LICENSE', text): continue
        if text.strip(): yield str(f.relative_to(root)), '\n'.join(l.rstrip() for l in text.split('\n'))


def build():
    groups, index, without = {}, [], []
    for p in packages():
        name = f"{p['name']} {p['version']}"
        index.append(f"{name} | {p['license'] or 'see its text'} | {p['repository'] or 'https://crates.io/crates/' + p['name']}")
        found = list(texts(p))
        for file, text in found: groups.setdefault(text, []).append(f'{name} ({file})')
        if not found: without.append(f"{name} | {p['license']} | {', '.join(p['authors']) or 'its authors'}")
    line = '=' * 100
    out = ['THIRD-PARTY LICENSES', '',
           'The binaries of oversight contain the software listed here, each under its own license. oversight and λORM are under the',
           'Elastic License 2.0, which does not apply to this software. Where a license gives a choice, the permissive one is taken',
           '(never the GPL or the LGPL).', '', f'{line}', 'SOFTWARE', line, '', *index, '',
           line, 'WITHOUT A LICENSE FILE IN THEIR PACKAGE (license | authors); the standard texts are below', line, '', *without, '']
    for text, users in groups.items(): out += [line, *users, line, '', text, '']
    return '\n'.join(out), index, without


def check(content):
    errors = []
    if not OUT.exists() or OUT.read_text('utf8') != content: errors.append(f'{OUT.relative_to(ROOT)} is out of date: scripts/licenses.py')
    license = (ROOT / 'LICENSE').read_bytes()
    for copy in COPIES:
        if not (ROOT / copy).exists() or (ROOT / copy).read_bytes() != license: errors.append(f'{copy}: missing, or not the LICENSE of the root')
    icons, notices = RUST / 'crates/known/catalog/icons', (RUST / 'THIRD_PARTY_NOTICES.md').read_text('utf8')
    listed, there = set(re.findall(r'^- `([^`]+\.svg)`', notices, re.M)), {f.name for f in icons.glob('*.svg')}
    errors += [f'{f}: a logo without its origin in THIRD_PARTY_NOTICES.md' for f in sorted(there - listed)]
    errors += [f'{f}: in THIRD_PARTY_NOTICES.md, but there is no such logo' for f in sorted(listed - there)]
    return errors


content, index, without = build()
if sys.argv[1:] == ['check']:
    errors = check(content)
    if errors: sys.exit('licenses:\n  ' + '\n  '.join(errors))
    print(f'licenses: ok ({len(index)} crates)')
else:
    OUT.write_text(content, 'utf8')
    print(f'{OUT.relative_to(ROOT)}: {len(index)} crates, {len(content) // 1024} KB; without a text of their own:', *without, sep='\n  ')
