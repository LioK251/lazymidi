"""Exercise the packaged desktop app and optional engine in isolated storage."""
import argparse
import base64
import hashlib
import json
import math
import os
import pathlib
import shutil
import struct
import subprocess
import tempfile
import wave


def seed_library(data, source_midi=None, device='cpu'):
    converted = data / 'converted'
    converted.mkdir(parents=True)
    song = converted / 'smoke.mid'
    if source_midi:
        shutil.copyfile(source_midi, song)
    else:
        # A two-note chord at 480 PPQ with unequal releases and running status.
        song.write_bytes(bytes.fromhex(
            '4d546864 00000006 0001 0001 01e0 4d54726b 00000014 '
            '00904850 004c50 8268804840 8c184c40 00ff2f00'))
    backgrounds = data / 'visualizer_backgrounds'
    backgrounds.mkdir()
    (backgrounds / 'smoke.png').write_bytes(base64.b64decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAFUlEQVR4nGO8ceUIAzbAhFV00EoAAOnLAoDrgtGZAAAAAElFTkSuQmCC'))
    (data / 'settings.json').write_text(json.dumps({
        'compute_device': device,
        'visualizer_style': 'sketch', 'visualizer_soundfont': 'builtin',
        'visualizer_scenes': {'sketch': {'keyboard': 'sketch', 'mode': 'image',
                                        'media_type': 'image', 'media_url': '/visualizer-backgrounds/smoke.png'}}
    }), encoding='utf-8')
    fonts = data / 'soundfonts'
    fonts.mkdir()
    size = 65 * 1024 * 1024
    with (fonts / 'smoke-large.sf2').open('wb') as font:
        font.write(struct.pack('<4sI4s', b'RIFF', size - 8, b'sfbk'))
        font.truncate(size)


def write_phrase(path):
    rate = 44_100
    samples = bytearray(rate * 6 * 2)
    duration = 0.85
    partials = [1, 0.34, 0.20, 0.13, 0.09, 0.065, 0.04, 0.025]
    # The generated recording of this C-major arpeggio is dedicated to the public domain (CC0).
    for index, key in enumerate([60, 64, 67]):
        start = round(rate * (0.15 + index * (duration + 0.2)))
        frequency = 440 * 2 ** ((key - 69) / 12)
        for frame in range(round(rate * duration)):
            t = frame / rate
            phase = math.tau * frequency * t
            tone = sum(level * math.sin(phase * n * math.sqrt(1 + 0.00005 * n * n))
                       * math.exp(-t * (0.5 + 1.8 * math.sqrt(n))) for n, level in enumerate(partials, 1))
            envelope = min(1, t / 0.003) * min(1, (duration - t) / 0.10)
            struct.pack_into('<h', samples, (start + frame) * 2, round(15000 * tone * envelope))
    with wave.open(str(path), 'wb') as wav:
        wav.setparams((1, 2, rate, 0, 'NONE', 'not compressed'))
        wav.writeframes(samples)


def run_smoke(executable, receipt, flags, wooting_bundled):
    process = subprocess.run([str(executable), '--smoke-test', str(receipt), '--overlays', '--converter'],
                             timeout=400 if receipt.with_suffix('.wav').is_file() else 150, creationflags=flags)
    if not receipt.is_file():
        process.check_returncode()
        raise RuntimeError(f'Packaged app did not write {receipt}')
    result = json.loads(receipt.read_text(encoding='utf-8'))
    if result.get('error'):
        raise RuntimeError(f'{receipt.name}: {result["error"]}')
    process.check_returncode()
    assert result['native_frontend_ready'] and result['converter'] and len(result['overlays']) == 2, result
    snapshot = result['snapshot']
    assert not snapshot['analog_enabled'] and not snapshot['qwerty_enabled'], snapshot
    assert snapshot['sdk_version'] is None, snapshot
    if wooting_bundled:
        assert snapshot['sdk_found'] == 'Built into lazymidi', snapshot['sdk_found']
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=pathlib.Path)
    parser.add_argument('--midi', type=pathlib.Path)
    parser.add_argument('--wooting-bundled', action='store_true')
    parser.add_argument('--engine', choices=['cpu', 'cuda', 'mps'], action='append', default=[],
                        help='Also install and transcribe with this provider in a fresh directory.')
    args = parser.parse_args()
    executable = args.executable.resolve(strict=True)
    original = hashlib.sha256(args.midi.read_bytes()).digest() if args.midi else None
    flags = subprocess.CREATE_NO_WINDOW if os.name == 'nt' else 0
    with tempfile.TemporaryDirectory(prefix='lazymidi-native-check-') as directory:
        root = pathlib.Path(directory)
        receipt = root / 'startup.json'
        seed_library(receipt.with_suffix('.converter') / 'data', args.midi)
        startup = run_smoke(executable, receipt, flags, args.wooting_bundled)
        assert startup['audio'] is None, startup['audio']
        for device in dict.fromkeys(args.engine):
            receipt = root / device / 'phrase.json'
            library = receipt.with_suffix('.converter') / 'data'
            seed_library(library, device=device)
            wav = receipt.with_suffix('.wav')
            write_phrase(wav)
            original_audio = hashlib.sha256(wav.read_bytes()).digest()
            subprocess.run([str(executable), '--verify-native-engine', str(library.parent / 'native'), device],
                           timeout=1200, creationflags=flags, check=True)
            result = run_smoke(executable, receipt, flags, args.wooting_bundled)['audio']
            assert result and {60, 64, 67}.issubset(result['pitches']) and result['piano_notes'] >= 3, result
            name = result['midi_filename']
            assert pathlib.Path(name).name == name and name != 'smoke.mid', name
            midi = (library / 'converted' / name).read_bytes()
            assert midi.startswith(b'MThd') and b'MTrk' in midi, name
            history = json.loads((library / 'history.json').read_text(encoding='utf-8'))
            assert any(row.get('midi_name') == name and row.get('type') == 'file' for row in history), history
            assert hashlib.sha256(wav.read_bytes()).digest() == original_audio, 'Source audio changed'
            print(f'{device}: converted the packaged audio fixture to {name}, verified C4/E4/G4 and generated Piano notation.')
    if args.midi:
        assert hashlib.sha256(args.midi.read_bytes()).digest() == original, 'Source MIDI changed'
    print('Verified packaged frontend, floating windows, native Converter and Piano with musical output off.')


if __name__ == '__main__':
    main()
