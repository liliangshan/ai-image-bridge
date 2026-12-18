#!/usr/bin/env python3
"""Local self-signed macOS builds. Never change certificate trust settings."""
import base64, hashlib, json, os, platform, secrets, shutil, subprocess, sys, tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
KEYS = Path.home()/'.ai-image-bridge-signing'
CERT, CODE, UPDATE, PASS = [KEYS/n for n in ('identity.crt','code.pem','update.pem','passphrase')]
PIN = ROOT/'scripts/community-public.json'
IDENTIFIER = 'com.liliangshan.aiimagebridge'
SSL = os.getenv('OPENSSL','openssl')

def run(*args, data=None, cwd=None):
    env=dict(os.environ)
    if PASS.is_file():
        env['BRIDGE_SIGNING_PASSPHRASE']=PASS.read_text().strip()
    result = subprocess.run(args, input=data, cwd=cwd, stdout=subprocess.PIPE, env=env)
    if result.returncode:
        raise SystemExit(f'{args[0]} {args[1]} failed; no fallback')
    return result.stdout

def b64(data):
    return base64.b64encode(data).decode('ascii')

def init():
    if PIN.exists() or KEYS.exists():
        raise SystemExit('Existing identity: do not regenerate. Restore your backup instead.')
    KEYS.mkdir(mode=0o700)
    PASS.write_text(secrets.token_hex(48))
    for kind, path in [('RSA', CODE), ('ED25519', UPDATE)]:
        params = ['-pkeyopt','rsa_keygen_bits:3072'] if kind=='RSA' else []
        run(SSL,'genpkey','-quiet','-algorithm',kind,*params,'-aes-256-cbc','-pass','env:BRIDGE_SIGNING_PASSPHRASE','-out',path)
    run(SSL,'req','-new','-x509','-key',CODE,'-passin','env:BRIDGE_SIGNING_PASSPHRASE','-sha256','-days','3650',
        '-subj','/CN=AI Image Bridge Community Signing','-addext','basicConstraints=critical,CA:FALSE',
        '-addext','keyUsage=critical,digitalSignature','-addext','extendedKeyUsage=critical,codeSigning','-out',CERT)
    PIN.write_text(json.dumps(public(),indent=2)+'\n')
    PIN.chmod(0o644)

def public():
    for path in (KEYS, CODE, UPDATE, PASS, CERT):
        if path.is_symlink() or path.stat().st_uid!=os.getuid() or path.stat().st_mode & 0o077:
            raise SystemExit('Unsafe signing storage permissions')
    der=run(SSL,'x509','-in',CERT,'-outform','DER')
    key=run(SSL,'pkey','-passin','env:BRIDGE_SIGNING_PASSPHRASE','-in',UPDATE,'-pubout','-outform','DER')
    if len(key)!=44 or key[:12].hex()!='302a300506032b6570032100':
        raise SystemExit('Expected an Ed25519 update key')
    return {'certificate_sha256':hashlib.sha256(der).hexdigest(),'update_key':b64(key[12:])}

def sign_app(app, tmp, pin):
    app=Path(app).resolve()
    chain=tmp/'community.keychain-db'
    password=secrets.token_hex(32)
    p12=tmp/'identity.p12'
    run(SSL,'pkcs12','-export','-inkey',CODE,'-in',CERT,'-passin','env:BRIDGE_SIGNING_PASSPHRASE',
        '-keypbe','PBE-SHA1-3DES','-certpbe','PBE-SHA1-3DES','-macalg','sha1','-passout','stdin','-out',p12,data=password.encode()+b'\n')
    fingerprint=hashlib.sha1(run(SSL,'x509','-in',CERT,'-outform','DER')).hexdigest().upper()
    requirement=f'identifier "{IDENTIFIER}" and certificate leaf = H"{fingerprint}"'
    previous=[line.strip().strip('"') for line in run('security','list-keychains','-d','user').decode().splitlines() if line.strip()]
    previous_default=subprocess.run(['security','default-keychain','-d','user'],stdout=subprocess.PIPE).stdout.decode().strip().strip('"')
    run('security','create-keychain','-p',password,chain)
    try:
        run('security','unlock-keychain','-p',password,chain)
        run('security','import',p12,'-k',chain,'-P',password,'-T','/usr/bin/codesign')
        p12.unlink()
        run('security','set-key-partition-list','-S','apple-tool:,apple:,codesign:','-s','-k',password,chain)
        run('security','list-keychains','-d','user','-s',str(chain))
        run('security','default-keychain','-s',str(chain))
        print(run('security','find-identity','-p','codesigning',str(chain)).decode().strip())
        run('codesign','--force','--keychain',chain,'--sign',fingerprint,'--timestamp=none','--options','runtime','-r='+'designated => '+requirement,app)
    finally:
        if previous_default:
            subprocess.run(['security','default-keychain','-s',previous_default],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        if previous:
            subprocess.run(['security','list-keychains','-d','user','-s',*previous],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
        subprocess.run(['security','delete-keychain',str(chain)],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    run('codesign','--verify','--deep','--strict','-R='+requirement,app)
    run('codesign','-d','--extract-certificates',app,cwd=tmp)
    if hashlib.sha256((tmp/'codesign0').read_bytes()).hexdigest()!=pin['certificate_sha256']:
        raise SystemExit('Unexpected signing certificate')

def build(prebuilt=False):
    pin = json.loads(PIN.read_text())
    if public()!=pin:
        raise SystemExit('Signing identity changed')
    config=json.loads((ROOT/'tauri.conf.json').read_text())
    if config['identifier']!=IDENTIFIER:
        raise SystemExit('Unexpected bundle identifier')
    os.environ['BRIDGE_UPDATE_PUBLIC_KEY']=pin['update_key']
    cli=[os.environ['TAURI_BIN']] if os.getenv('TAURI_BIN') else ['cargo','tauri']
    if not prebuilt: run(*cli,'build','--bundles','app','--config','{"bundle":{"active":true,"icon":["icons/icon.png"]}}','--','--locked')
    app=ROOT/'target/release/bundle/macos/AI Image Bridge.app'
    import plistlib
    info=plistlib.loads((app/'Contents/Info.plist').read_bytes())
    version=info['CFBundleShortVersionString']
    if info['CFBundleIdentifier']!=IDENTIFIER:
        raise SystemExit('Incorrect app identity')
    target='macos-'+{'arm64':'aarch64','x86_64':'x86_64'}[platform.machine()]
    out=ROOT/'target/community'/version
    out.mkdir(parents=True,exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out) as folder:
        tmp=Path(folder)
        sign_app(app,tmp,pin)
        stage=tmp/'volume'
        stage.mkdir()
        run('ditto',app,stage/app.name)
        (stage/'Applications').symlink_to('/Applications')
        dmg=tmp/(target+'.dmg')
        run('hdiutil','create','-srcfolder',stage,'-volname','AI Image Bridge','-format','UDZO',dmg)
        run('hdiutil','verify',dmg)
        def sign(message):
            src=tmp/'input'
            src.write_bytes(message)
            sig=run(SSL,'pkeyutl','-sign','-rawin','-inkey',UPDATE,'-passin','env:BRIDGE_SIGNING_PASSPHRASE','-in',src)
            (tmp/'signature').write_bytes(sig)
            (tmp/'pub').write_bytes(bytes.fromhex('302a300506032b6570032100')+base64.b64decode(pin['update_key']))
            run(SSL,'pkeyutl','-verify','-rawin','-pubin','-keyform','DER','-inkey',tmp/'pub','-in',src,'-sigfile',tmp/'signature')
            return b64(sig)
        blob=dmg.read_bytes()
        signature=sign(f'ai-image-bridge:{target}:{version}\n'.encode()+blob)
        payload=json.dumps(dict(version=version,target=target,notes=os.getenv('COMMUNITY_NOTES','Community build (self-signed, not notarized).'),signature=signature)).encode()
        manifest=tmp/(target+'.json')
        manifest.write_text(json.dumps(dict(payload=b64(payload),signature=sign(payload)))+'\n')
        sums=tmp/'SHA256SUMS'
        sums.write_text(''.join(hashlib.sha256(p.read_bytes()).hexdigest()+'  '+p.name+'\n' for p in (dmg,manifest)))
        for path in (dmg,manifest,sums):
            path.replace(out/path.name)
    print(out)

def install_identity():
    KEYS.mkdir(mode=0o700, exist_ok=True)
    KEYS.chmod(0o700)
    material=json.loads(base64.b64decode(os.environ.pop('COMMUNITY_IDENTITY')))
    for name in ('identity.crt','code.pem','update.pem','passphrase'):
        dest=KEYS/name
        dest.touch(mode=0o600)
        dest.chmod(0o600)
        dest.write_bytes(base64.b64decode(material[name]))

MAGIC={'exe':b'MZ','deb':b'!<arch>\n','dmg':b'koly'}

def release_ci(spec_path):
    """Sign prebuilt packages and write update manifests for one release."""
    import plistlib
    pin=json.loads(PIN.read_text())
    if public()!=pin:
        raise SystemExit('Signing identity changed')
    spec=json.loads(Path(spec_path).read_text())
    version=spec['version']
    out=ROOT/'target'/'release-assets'
    out.mkdir(parents=True,exist_ok=True)
    produced=[]
    (ROOT/'target').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT/'target') as folder:
        tmp=Path(folder)
        def sign(message):
            src=tmp/'input'
            src.write_bytes(message)
            sig=run(SSL,'pkeyutl','-sign','-rawin','-inkey',UPDATE,'-passin','env:BRIDGE_SIGNING_PASSPHRASE','-in',src)
            (tmp/'signature').write_bytes(sig)
            (tmp/'pub').write_bytes(bytes.fromhex('302a300506032b6570032100')+base64.b64decode(pin['update_key']))
            run(SSL,'pkeyutl','-verify','-rawin','-pubin','-keyform','DER','-inkey',tmp/'pub','-in',src,'-sigfile',tmp/'signature')
            return b64(sig)
        def publish(target,blob,notes,ext):
            magic_ok = blob[-512:-508]==b'koly' if ext=='dmg' else blob.startswith(MAGIC[ext])
            if not magic_ok or len(blob)<1024:
                raise SystemExit(f'Invalid {ext} package for {target}')
            (out/f'{target}.{ext}').write_bytes(blob)
            signature=sign(f'ai-image-bridge:{target}:{version}\n'.encode()+blob)
            payload=json.dumps(dict(version=version,target=target,notes=notes,signature=signature)).encode()
            (out/f'{target}.json').write_text(json.dumps(dict(payload=b64(payload),signature=sign(payload)))+'\n')
            produced.extend([out/f'{target}.{ext}',out/f'{target}.json'])
        for item in spec['macos']:
            app=Path(item['app']).resolve();target=item['target']
            info=plistlib.loads((app/'Contents/Info.plist').read_bytes())
            archs=run('lipo','-archs',app/'Contents/MacOS/ai-image-bridge').decode().split()
            expected={'aarch64':'arm64','x86_64':'x86_64'}.get(target.split('-')[1])
            if info['CFBundleIdentifier']!=IDENTIFIER or info['CFBundleShortVersionString']!=version or expected is None or expected not in archs:
                raise SystemExit('Incorrect macOS app identity')
            sign_app(app,tmp,pin)
            stage=tmp/('volume-'+target)
            stage.mkdir()
            run('ditto',app,stage/app.name)
            (stage/'Applications').symlink_to('/Applications')
            dmg=tmp/f'{target}.dmg'
            run('hdiutil','create','-srcfolder',stage,'-volname','AI Image Bridge','-format','UDZO',dmg)
            run('hdiutil','verify',dmg)
            publish(target,dmg.read_bytes(),'Community build (self-signed, not notarized).','dmg')
        for item in spec['packages']:
            source=Path(item['file']);ext=source.suffix.lstrip('.').lower()
            if source.is_symlink() or ext not in ('exe','deb'):
                raise SystemExit('Invalid package path')
            publish(item['target'],source.read_bytes(),item['notes'],ext)
    (out/'SHA256SUMS').write_text(''.join(hashlib.sha256(p.read_bytes()).hexdigest()+'  '+p.name+'\n' for p in produced))
    print(out)

if __name__=='__main__':
    os.chdir(ROOT)
    if sys.argv[1:]==['init']:
        os.umask(0o077)
        init()
    elif sys.argv[1:]==['sign-ci'] and os.getenv('GITHUB_ACTIONS')=='true':
        try:
            install_identity()
            build(prebuilt=True)
        finally:
            shutil.rmtree(KEYS, ignore_errors=True)
    elif sys.argv[1:]==['build']:
        build()
    elif len(sys.argv)==3 and sys.argv[1]=='release-ci' and os.getenv('GITHUB_ACTIONS')=='true':
        try:
            install_identity()
            release_ci(sys.argv[2])
        finally:
            shutil.rmtree(KEYS, ignore_errors=True)
    else:
        raise SystemExit('Choose init, build, sign-ci or release-ci')
