"""Build native CI packages without release or publishing privileges."""
import base64, hashlib, json, os, platform, re, secrets, shutil, subprocess, sys, tempfile
from pathlib import Path


def run(*args):
    if subprocess.run(args, check=False).returncode:
        raise SystemExit('Native verification failed: ' + str(args[0]))


def require(*names):
    for name in names:
        if not os.getenv(name):
            raise SystemExit('Missing ' + name)


def mac_sign(tmp, cert, password):
    require('APPLE_ID','APPLE_PASSWORD','APPLE_TEAM_ID','BRIDGE_RELEASE_IDENTITY',
            'BRIDGE_RELEASE_TEAM','BRIDGE_RELEASE_POLICY_SHA256')
    keychain = str(tmp/'build.keychain-db')
    key = secrets.token_hex(32)
    run('security','create-keychain','-p',key,keychain)
    try:
        run('security','unlock-keychain','-p',key,keychain)
        run('security','set-keychain-settings','-lut','7200',keychain)
        run('security','import',cert,'-k',keychain,'-P',password,'-T','/usr/bin/codesign')
        cert.unlink()
        run('security','set-key-partition-list','-S','apple-tool:,apple:,codesign:','-s','-k',key,keychain)
        run('security','list-keychains','-d','user','-s',keychain)
        os.environ['TAURI_BIN'] = str(Path('node_modules/.bin/tauri').absolute())
        run(sys.executable,'scripts/sign_macos.py','release')
        app=Path('target/signed-release/release/bundle/macos/AI Image Bridge.app')
        installer=Path('AI-Image-Bridge.dmg')
        run('hdiutil','create','-srcfolder',app,'-format','UDZO',installer)
        run('codesign','--timestamp','--sign',os.environ['BRIDGE_RELEASE_IDENTITY'],installer)
        run('codesign','--verify','--strict',installer)
        run('xcrun','notarytool','submit',installer,'--apple-id',os.environ['APPLE_ID'],
            '--team-id',os.environ['APPLE_TEAM_ID'],'--password',os.environ['APPLE_PASSWORD'],'--wait')
        run('xcrun','stapler','staple',installer)
        run('xcrun','stapler','validate',installer)
    finally:
        run('security','delete-keychain',keychain)


def build(windows, signed):
    options = {'bundle': {'active': True}}
    if windows and signed:
        options['bundle']['windows'] = {'certificateThumbprint':os.environ['WIN_PIN'],
            'digestAlgorithm':'sha256','timestampUrl':'http://timestamp.digicert.com'}
    run('node','node_modules/@tauri-apps/cli/tauri.js','build','--bundles',
        'nsis' if windows else 'dmg','--config',json.dumps(options),'--','--locked')


def win_sign(cert):
    require('WIN_PIN','PASS')
    if not re.fullmatch('[A-Fa-f0-9]{40}',os.environ['WIN_PIN']):
        raise SystemExit('Invalid signer pin')
    os.environ['PFX_FILE'] = str(cert)
    run('pwsh','-NoProfile','-Command',r'''
      $ErrorActionPreference='Stop'
      $pwdSecure=ConvertTo-SecureString $env:PASS -AsPlainText -Force
      $cert=Import-PfxCertificate -FilePath $env:PFX_FILE -CertStoreLocation Cert:\CurrentUser\My -Password $pwdSecure
      if ($cert.Thumbprint -ne $env:WIN_PIN -or !$cert.HasPrivateKey) {throw 'Certificate mismatch'}
    ''')
    cert.unlink()
    os.environ.pop('PASS')
    try:
        build(True,True)
        run('pwsh','-NoProfile','-Command',r'''
          $ErrorActionPreference='Stop'
          $exe=Get-Item target/release/ai-image-bridge.exe
          $installer=@(Get-ChildItem target/release/bundle/nsis/*.exe)
          if ($installer.Count -ne 1) {throw 'Installer count'}
          foreach ($file in @($exe,$installer[0])) {
            $s=Get-AuthenticodeSignature -LiteralPath $file.FullName
            if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Thumbprint -ne $env:WIN_PIN -or !$s.TimeStamperCertificate) {throw 'Signature check failed'}
          }
        ''')
    finally:
        run('pwsh','-NoProfile','-Command',r'Remove-Item -LiteralPath "Cert:\CurrentUser\My\$env:WIN_PIN" -DeleteKey -ErrorAction Stop')


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def collect(installer, signed):
    if installer.is_symlink() or not installer.is_file() or installer.stat().st_size < 1024:
        raise SystemExit('Invalid package')
    out = Path('packages')
    out.mkdir()
    copy = out / installer.name
    shutil.copyfile(installer, copy)
    if sha(copy) != sha(installer):
        raise SystemExit('Package checksum mismatch')
    metadata = out / 'build.json'
    metadata.write_text(json.dumps(dict(commit=os.environ['GITHUB_SHA'],os=platform.system(),
        arch=platform.machine(),signed=signed,lock=sha(Path('Cargo.lock')),file=copy.name,
        rust=subprocess.check_output(['rustc','-V'],text=True).strip()),indent=2))
    (out/'SHA256SUMS').write_text(''.join(f'{sha(p)}  {p.name}\n' for p in (copy,metadata)))


def main():
    require('GITHUB_SHA','RUNNER_TEMP')
    if os.getenv('GITHUB_ACTIONS')!='true' or sys.argv[1:] not in (['test'],['signed']):
        raise SystemExit('CI only')
    signed = sys.argv[1]=='signed'
    win = sys.platform=='win32'
    if not win and sys.platform!='darwin':
        raise SystemExit('Unsupported runner')
    if signed:
        require('P12','PASS')
        with tempfile.TemporaryDirectory(dir=os.environ['RUNNER_TEMP']) as folder:
            tmp=Path(folder)
            cert=tmp/'sign.p12'
            cert.write_bytes(base64.b64decode(os.environ.pop('P12'),validate=True))
            if win:
                win_sign(cert)
            else:
                mac_sign(tmp,cert,os.environ.pop('PASS'))
    else:
        build(win,False)
    run('git','diff','--exit-code','--','Cargo.lock')
    if signed and not win:
        installer=Path('AI-Image-Bridge.dmg')
    else:
        installer, = Path('target/release/bundle').glob('nsis/*.exe' if win else 'dmg/*.dmg')
    if not win:
        run('hdiutil','verify',installer)
    collect(installer,signed)


if __name__=='__main__':
    main()
