#!/usr/bin/env python3
"""Converts an AME Wizard playbook (extracted folder) into an Apex playbook.json.

Usage: convert_ame.py <extracted-dir> <out-dir>
Writes <out-dir>/playbook.json and copies Executables (minus the apps) to <out-dir>/Executables.

The playbook/ folder in this repository was converted once and then edited by hand: several
scripts and steps were rewritten. Edit it directly. Converting over it would bring the old
scripts back, so this tool refuses to write into a folder that already has a playbook.
"""
import json, re, shutil, sys, collections
from pathlib import Path
import xml.etree.ElementTree as ET
import yaml

src, out = Path(sys.argv[1]), Path(sys.argv[2])
if (out / 'playbook.json').exists():
    sys.exit(f'{out} already has a playbook. Pick an empty folder.')

class L(yaml.SafeLoader):
    pass

def tagged(loader, suffix, node):
    if isinstance(node, yaml.MappingNode):
        v = loader.construct_mapping(node, deep=True)
    elif isinstance(node, yaml.ScalarNode):
        v = loader.construct_scalar(node)
        v = None if v == '' else v
    else:
        v = loader.construct_sequence(node, deep=True)
    return ('!' + suffix.rstrip(':'), v)
L.add_multi_constructor('!', tagged)

def load(p):
    return yaml.load(open(p, encoding='utf-8-sig'), Loader=L)

def actions_of(doc):
    items = []
    for a in doc.get('actions') or []:
        if isinstance(a, dict):
            # `- !run:` followed by sibling keys: the tag is a key with None value.
            tags = [k for k in a if isinstance(k, tuple)]
            if not tags:
                continue
            k = tags[0]
            args = a[k]
            if args is None:
                args = {kk: vv for kk, vv in a.items() if not isinstance(kk, tuple)}
            items.append((k[0] if isinstance(k, tuple) else k, args or {}))
        elif isinstance(a, tuple):
            items.append((a[0], a[1] or {}))
    return items

REG_KIND = {'REG_DWORD': 'DWord', 'REG_QWORD': 'QWord', 'REG_SZ': 'String', 'REG_EXPAND_SZ': 'ExpandString'}
unknown = collections.Counter()

def q(s):
    return s.replace('"', '""')

def num(s):
    s = str(s).strip()
    return int(s, 16) if s.lower().startswith('0x') else int(s)

def reg_step(a, ti):
    path, name = a.get('path', ''), a.get('value', '')
    typ = str(a.get('type', 'REG_SZ')).upper()
    data = a.get('data', '')
    if typ in REG_KIND:
        if typ in ('REG_DWORD', 'REG_QWORD'):
            try:
                val = num(data)
            except Exception:
                val = 0
        else:
            val = '' if data is None else str(data)
        return {'type': 'registry', 'path': path, 'name': name, 'kind': REG_KIND[typ], 'value': val}
    # BINARY / MULTI_SZ: let reg.exe do it
    d = '' if data is None else str(data)
    if typ == 'REG_BINARY':
        d = re.sub(r'[^0-9A-Fa-f]', '', d)
    flag = '/ve' if name == '' else f'/v "{name}"'
    sep = ' /s "\\0"' if typ == 'REG_MULTI_SZ' else ''
    return {'type': 'cmd', 'command': f'reg add "{path}" {flag} /t {typ} /d "{d}"{sep} /f'}

def convert(kind, a):
    """Returns a list of Apex steps for one AME action."""
    if kind == '!registryValue':
        return [reg_step(a, False)]
    if kind == '!registryKey':
        op = str(a.get('operation', 'add')).lower()
        if op == 'delete':
            return [{'type': 'registryDeleteKey', 'path': a['path']}]
        return [{'type': 'cmd', 'command': f'reg add "{a["path"]}" /f'}]
    if kind == '!cmd':
        return [{'type': 'cmd', 'command': str(a.get('command', '')).strip()}]
    if kind == '!powerShell':
        return [{'type': 'powershell', 'command': str(a.get('command', '')).strip()}]
    if kind == '!writeStatus':
        return [{'type': 'status', 'command': str(a.get('status', ''))}]
    if kind == '!service':
        op, n = str(a.get('operation', 'change')).lower(), a.get('name', '')
        if op == 'delete':
            return [{'type': 'cmd', 'command': f'sc stop "{n}" >nul 2>&1 & sc delete "{n}"'}]
        if op == 'stop':
            return [{'type': 'cmd', 'command': f'sc stop "{n}"'}]
        if op == 'start':
            return [{'type': 'cmd', 'command': f'sc start "{n}"'}]
        return [{'type': 'service', 'name': n, 'start': int(a.get('startup', 4))}]
    if kind == '!scheduledTask':
        op, p = str(a.get('operation', 'disable')).lower(), a.get('path', '')
        if op == 'delete':
            return [{'type': 'cmd', 'command': f'schtasks /Delete /TN "{p}" /F'}]
        if op == 'enable':
            return [{'type': 'cmd', 'command': f'schtasks /Change /TN "{p}" /ENABLE'}]
        return [{'type': 'cmd', 'command': f'schtasks /Change /TN "{p}" /DISABLE'}]
    if kind == '!taskKill':
        n = str(a.get('name', ''))
        n = n if n.lower().endswith('.exe') else n + '.exe'
        return [{'type': 'cmd', 'command': f'taskkill /F /IM "{n}" /T'}]
    if kind == '!file':
        p = a.get('path', '')
        op = str(a.get('operation', 'delete')).lower()
        if op == 'delete':
            return [{'type': 'powershell', 'command': f"Remove-Item -Path '{p}' -Recurse -Force -ErrorAction SilentlyContinue"}]
        unknown['file:' + op] += 1
        return []
    if kind == '!run':
        exe, args = str(a.get('exe', '')), str(a.get('args', '') or '')
        if a.get('exeDir'):
            exe = '%APEX_EXE%\\' + exe
        # Run from the Executables folder like AME does for exeDir.
        low = exe.lower()
        cmd = f'"{exe}" {args}'.strip() if not low.endswith('powershell') and 'powershell' not in low else f'{exe} {args}'
        wait = a.get('wait', True)
        pre = 'cd /d "%APEX_EXE%" & ' if a.get('exeDir') else ''
        full = f'{pre}{cmd}' if wait else f'{pre}start "" {cmd}'
        return [{'type': 'cmd', 'command': full}]
    if kind == '!appx':
        op, n = str(a.get('operation', 'remove')).lower(), a.get('name', '')
        if op == 'clearcache':
            return [{'type': 'powershell', 'command': f"Get-AppxPackage -AllUsers '{n}' | ForEach-Object {{ $d = Join-Path $env:LOCALAPPDATA ('Packages\\' + $_.PackageFamilyName + '\\AC\\INetCache'); if (Test-Path $d) {{ Remove-Item $d -Recurse -Force -ErrorAction SilentlyContinue }} }}"}]
        return [{'type': 'powershell', 'command': f"Get-AppxPackage -AllUsers '{n}' | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue; Get-AppxProvisionedPackage -Online | Where-Object {{ $_.DisplayName -like '{n}' }} | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue"}]
    if kind == '!download':
        u, d = a.get('url', ''), a.get('destination', '')
        return [{'type': 'powershell', 'command': f"Invoke-WebRequest -UseBasicParsing -Uri '{u}' -OutFile (Join-Path $env:APEX_EXE '{d}')"}]
    unknown[kind] += 1
    return []

def flatten(doc_path, ti_default=False):
    doc = load(doc_path)
    ti = str(doc.get('privilege', '')).lower() == 'trustedinstaller' or ti_default
    steps = []
    for kind, a in actions_of(doc):
        if kind == '!task':
            continue
        runas = str(a.get('runas', '')).lower() if isinstance(a, dict) else ''
        st = convert(kind, a if isinstance(a, dict) else {})
        for s in st:
            if ti or runas == 'trustedinstaller':
                s['runas'] = 'ti'
            if isinstance(a, dict) and str(a.get('errorAction', '')).lower() == 'halt':
                s['halt'] = True
            steps.append(s)
    return doc, steps

conf = ET.parse(src / 'playbook.conf').getroot()
g = lambda t: (conf.findtext(t) or '').strip()

DEFAULT_ON = {'tweak-registry', 'tweak-cmd', 'tweak-power', 'tweak-powershell', 'custom-dark-theme', 'custom-centered-taskbar'}
DESC = {
    'debloat-edge': 'Uninstalls Microsoft Edge and its updater. Make sure you have another browser first.',
    'debloat-ai': 'Removes Copilot and turns off Windows AI features.',
    'debloat-onedrive': 'Moves your folders out of OneDrive, then uninstalls it.',
    'tweak-registry': 'About 1,100 registry changes for privacy, telemetry, performance and Windows behavior.',
    'tweak-cmd': 'Command-line tweaks: services, scheduled tasks, boot settings and network settings.',
    'tweak-power': 'Ultimate Performance power plan, and no sleep or screen-off timeouts when plugged in.',
    'tweak-powershell': 'PowerShell tweaks, including removing preinstalled Microsoft Store apps.',
    'custom-hide-desktop-icons': 'Hides the desktop icons. Nothing is deleted.',
    'custom-dark-theme': 'Dark mode for apps and Windows.',
    'custom-centered-taskbar': 'Centers the taskbar icons (Windows 11).',
    'custom-basic-wallpaper': 'Replaces the wallpaper with a plain black one.',
    'defender-enable': 'Keeps Microsoft Defender on, with sample uploads and reporting turned off.',
    'defender-disable': 'Turns off Microsoft Defender, SmartScreen and related services. Faster, but the PC is no longer protected by Defender.',
    'toolkit-install': 'Installs Splure OS Apex to Program Files with a Start menu shortcut, so you can change tweaks later.',
    'toolkit-skip': 'Leaves Apex out. Tweaks stay applied but you will not get the app.',
}
options = []
for page in conf.find('FeaturePages'):
    kind = 'radio' if page.tag == 'RadioPage' else 'checkbox'
    default = page.get('DefaultOption')
    items = []
    for o in page.find('Options'):
        oid = o.findtext('Name')
        items.append({'id': oid, 'text': o.findtext('Text').strip().replace('For' + 'ge', 'Apex'),
                      'description': DESC.get(oid, ''),
                      'default': (oid == default) if kind == 'radio' else (oid in DEFAULT_ON)})
    options.append({'kind': kind, 'title': page.get('Description', '').replace('For' + 'ge', 'Apex'), 'items': items})

main = load(src / 'Configuration' / 'main.yml')
stages, loose = [], []

def flush(name):
    global loose
    if loose:
        stages.append({'name': name, 'steps': loose})
        loose = []

for kind, a in actions_of(main):
    if kind == '!task':
        flush('Preparing')
        rel = a['path'].replace('\\', '/')
        if 'install-toolkit' in rel:
            stages.append({'name': 'Install Splure OS Apex', 'option': a.get('option'),
                           'steps': [{'type': 'installApex', 'runas': 'ti'}]})
            continue
        if rel.endswith('powershell-tweaks.yml') and 'powershell-tweaks-1' in str(rel):
            continue
        doc, steps = flatten(src / 'Configuration' / rel)
        if a.get('option') == 'debloat-edge':
            # Not in the AME playbook: unpin Edge everywhere once it is gone.
            unpin = (Path(__file__).parent / 'unpin_edge.ps1').read_text(encoding='utf-8').strip()
            steps.append({'type': 'powershell', 'command': unpin, 'runas': 'ti'})
        stages.append({'name': doc.get('title', rel), 'option': a.get('option'), 'steps': steps})
    else:
        for s in convert(kind, a if isinstance(a, dict) else {}):
            if isinstance(a, dict) and str(a.get('errorAction', '')).lower() == 'halt':
                s['halt'] = True
            loose.append(s)
            # main.yml's last block runs after the tasks
    if kind == '!task':
        pass
# loose steps before the first task are "Preparing"; the rest are "Finishing up".
# main.yml puts preparation first and cleanup last, so split on the stage list.
if loose:
    stages.append({'name': 'Finishing up', 'steps': loose})

REQ = {'NoAntivirus': 'NoThirdPartyAntivirus', 'DefenderToggled': 'DefenderRealtimeOff',
       'NoPendingUpdates': 'NoPendingReboot', 'PluggedIn': 'PluggedIn'}
reqs = ['Administrator'] + [REQ[r.text.strip()] for r in conf.find('Requirements') if r.text.strip() in REQ]

pb = {
    'name': g('Title') or g('Name'),
    'version': g('Version'),
    'description': 'Splure OS tweaks, optional debloating and look changes.',
    'supported_builds': [int(b.text) for b in conf.find('SupportedBuilds')],
    'requirements': reqs,
    'options': options,
    'stages': stages,
}
out.mkdir(parents=True, exist_ok=True)
(out / 'playbook.json').write_text(json.dumps(pb, indent=1), encoding='utf-8')
dst = out / 'Executables'
if dst.exists():
    shutil.rmtree(dst)
shutil.copytree(src / 'Executables', dst, ignore=shutil.ignore_patterns('SplureToolkit', 'SplureOSF' + 'orge'))
n = sum(len(s['steps']) for s in stages)
print('stages', len(stages), 'steps', n, 'options', sum(len(o['items']) for o in options))
print('unknown actions:', dict(unknown))
