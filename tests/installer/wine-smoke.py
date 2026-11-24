"""Run only inside an isolated Wine prefix; accepts a test-identity fixture installer."""
import os
import pathlib
import subprocess
import sys
import tempfile
import time

artifact = pathlib.Path(sys.argv[1]).resolve()
root = pathlib.Path(os.environ['TIA_SMOKE_ROOT']).resolve()
assert root.name.startswith('tia-installer-smoke-')
assert artifact.name.startswith('Tia-Migration-Test-')
wine = os.environ.get('TIA_SMOKE_WINE', '/opt/wine-cachyos/bin/wine')
wineserver = str(pathlib.Path(wine).with_name('wineserver'))
env = dict(os.environ, WINEPREFIX=str(root / 'prefix'), WINEDEBUG='-all', WINEDLLOVERRIDES='mscoree,mshtml=')

def run(*args):
    print('Running:', args[0], flush=True)
    with tempfile.TemporaryFile() as log:
        result = subprocess.run([wine, *args], env=env, stdout=log, stderr=subprocess.STDOUT, timeout=150)
        log.seek(0)
        output = log.read()
    if result.returncode:
        raise RuntimeError(str(args) + '\n' + output.decode(errors='replace')[-3000:])
    return output

try:
    run('wineboot', '-u')
    run('reg', 'add', r'HKLM\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', '/v', 'pv', '/t', 'REG_SZ', '/d', '123.0.0.0', '/f')
    # The real WebView2 client GUID used by the prerequisite check.
    run('reg', 'add', r'HKLM\Software\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', '/v', 'pv', '/t', 'REG_SZ', '/d', '123.0.0.0', '/f')
    target = root / 'prefix/drive_c/TiaSmoke'
    run(str(artifact), '/allusers', r'/D=C:\TiaSmoke')
    executables = list(target.glob('*.exe'))
    assert executables, 'Installer did not create executables'
    worker = target / 'Tia Patcher.exe'
    updater = target / 'Tia Updater.exe'
    assert worker.is_file(), 'Patch worker was not installed'
    assert updater.is_file(), 'Launcher updater was not installed'
    sentinel = target / 'game-sentinel.txt'
    sentinel.write_text('keep game data')
    run(str(artifact), '/allusers')
    assert sentinel.read_text() == 'keep game data'
    drive = target.parent
    setup_marker = drive / 'tia-fixture-setup-opened'
    assert setup_marker.is_file()
    setup_marker.unlink()
    run(str(artifact), '/UPDATE', '/R', '/allusers')
    assert sentinel.read_text() == 'keep game data'
    assert not setup_marker.exists(), 'Silent update unexpectedly opened setup UI'
    restart_marker = drive / 'tia-fixture-restarted'
    for _ in range(100):
        if restart_marker.is_file():
            break
        time.sleep(.1)
    assert restart_marker.is_file(), 'Launcher did not restart after update'

    uninstaller = next(target.glob('*ninstall*.exe'))
    run(str(uninstaller))
    for _ in range(100):
        if not uninstaller.exists():
            break
        time.sleep(.1)
    assert not uninstaller.exists(), 'Interactive uninstall did not complete'
    assert not worker.exists(), 'Patch worker was left behind'
    assert not updater.exists(), 'Launcher updater was left behind'
    assert sentinel.read_text() == 'keep game data'
    print('PASS: fresh install, existing path, silent update, interactive uninstall, game sentinel kept')
finally:
    subprocess.run([wineserver, '-k'], env=env, check=False)
