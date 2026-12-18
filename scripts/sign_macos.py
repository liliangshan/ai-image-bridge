#!/usr/bin/env python3
"""Build and verify a pinned macOS signing channel. No ad hoc fallback."""
import hashlib, json, os, plistlib, re, subprocess, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = 'com.liliangshan.aiimagebridge'

def require(ok, message):
    if not ok:
        raise SystemExit('Signing refused: ' + message)

def main():
    require(len(sys.argv) == 2 and sys.argv[1] in ('dev','release'), 'choose dev or release')
    dev = sys.argv[1] == 'dev'
    prefix = 'BRIDGE_DEV_' if dev else 'BRIDGE_RELEASE_'
    pin = os.getenv(prefix+'IDENTITY','').upper()
    team = os.getenv(prefix+'TEAM','')
    require(re.fullmatch('[A-F0-9]{40}',pin), 'set '+prefix+'IDENTITY to the certificate SHA-1 fingerprint; ad hoc signing is disabled')
    require(re.fullmatch('[A-Z0-9]{10}',team), 'missing or invalid '+prefix+'TEAM')
    identities = subprocess.check_output(['security','find-identity','-v','-p','codesigning'],text=True)
    names = re.findall(r'^\s*\d+\) '+pin+r' "([^"]+)"', identities, re.M)
    kind = 'Apple Development:' if dev else 'Developer ID Application:'
    require(len(names)==1 and names[0].startswith(kind), 'expected valid '+kind+' identity not available')
    os.chdir(ROOT)
    require(json.loads(Path('tauri.conf.json').read_text())['identifier']==BASE,'unexpected base identifier')
    identifier = BASE + ('.dev' if dev else '')
    name = 'AI Image Bridge' + (' Dev' if dev else '')
    config = {'identifier':identifier,'productName':name,'bundle':{'active':True,'macOS':{'signingIdentity':names[0],'hardenedRuntime':True}}}
    env = dict(os.environ, APPLE_SIGNING_IDENTITY=names[0], BRIDGE_CHANNEL=sys.argv[1])
    target = ROOT/'target'/('signed-'+sys.argv[1])
    env['CARGO_TARGET_DIR'] = str(target)
    cmd = [env['TAURI_BIN']] if env.get('TAURI_BIN') else ['cargo','tauri']
    cmd += ['build','--bundles','app','--config',json.dumps(config)]
    if dev:
        cmd += ['--features','development']
    cmd += ['--','--locked']
    subprocess.run(cmd,env=env,check=True)
    app = target/'release/bundle/macos'/(name+'.app')
    subprocess.run(['codesign','--verify','--deep','--strict',app],check=True)
    details = subprocess.check_output(['codesign','-dv','--verbose=4',app],stderr=subprocess.STDOUT,text=True)
    require('TeamIdentifier='+team in details.splitlines() and 'Identifier='+identifier in details.splitlines(),'bundle or team mismatch')
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(['codesign','-d','--extract-certificates',app],cwd=d,check=True)
        require(hashlib.sha1((Path(d)/'codesign0').read_bytes()).hexdigest().upper()==pin,'certificate mismatch')
    dr = subprocess.check_output(['codesign','-dr','-',app],stderr=subprocess.STDOUT,text=True)
    rule = next((line for line in dr.splitlines() if line.startswith('designated => ')), '')
    require(identifier in rule and 'anchor apple generic' in rule and 'cdhash' not in rule,'unstable designated requirement')
    raw = subprocess.check_output(['codesign','-d','--entitlements',':-',app],stderr=subprocess.DEVNULL)
    entitlements = plistlib.loads(raw) if raw.strip() else {}
    policy = hashlib.sha256(rule.encode()+plistlib.dumps(entitlements,sort_keys=True)).hexdigest()
    require(policy==env.get(prefix+'POLICY_SHA256'),f'review codesign -dr - and entitlements before pinning {prefix}POLICY_SHA256={policy}')
    if not dev:
        subprocess.run(['xcrun','stapler','validate',app],check=True)
        subprocess.run(['spctl','--assess','--type','execute',app],check=True)
    print('Verified:',app)

if __name__ == '__main__':
    main()
