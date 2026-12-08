/**
 * Guard: every static `t('a.b')` key used in mobile `src/` must exist in the
 * en and sk locale files. Runs scripts/i18n-missing-keys.mjs (also usable
 * standalone: `node scripts/i18n-missing-keys.mjs`).
 */

import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

describe('mobile i18n key coverage (en + sk)', () => {
  it('has no t() keys missing from en.json / sk.json', () => {
    const script = join(__dirname, 'scripts', 'i18n-missing-keys.mjs');
    let out = '';
    try {
      out = execFileSync(process.execPath, [script, '--json'], { encoding: 'utf8' });
    } catch (err) {
      out = (err as { stdout?: string }).stdout ?? '';
    }
    const report = JSON.parse(out) as Record<string, Array<{ key: string }>>;
    expect({ en: report.en.map((e) => e.key), sk: report.sk.map((e) => e.key) }).toEqual({
      en: [],
      sk: [],
    });
  });
});
