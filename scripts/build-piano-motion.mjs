import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const target = 'wasm32-unknown-unknown';
const dir = process.env.CARGO_TARGET_DIR || 'target';
execFileSync('cargo', ['build', '--locked', '--release', '--target', target, '-p', 'piano-motion', '--target-dir', dir],
  { stdio: 'inherit', windowsHide: true });
const bytes = readFileSync(join(dir, target, 'release', 'piano_motion.wasm'));
if (!WebAssembly.validate(bytes)) throw new Error('Invalid piano motion module.');
writeFileSync('public/converter/piano-motion.wasm', bytes);
