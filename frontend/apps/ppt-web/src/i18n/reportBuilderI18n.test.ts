/// <reference types="vitest/globals" />
/**
 * Custom Report Builder i18n regression guard.
 *
 * `features/reports/components/ReportBuilder.tsx` used to hardcode its English
 * UI copy. Every string is now routed through react-i18next under
 * `reports.builder.*`; this pins (1) key presence in all six locale bundles and
 * (2) that the component references them and carries no English literals.
 */

import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import cs from '../../messages/cs.json';
import de from '../../messages/de.json';
import en from '../../messages/en.json';
import hu from '../../messages/hu.json';
import pl from '../../messages/pl.json';
import sk from '../../messages/sk.json';

type Json = Record<string, unknown>;

const BUNDLES: Record<string, Json> = { en, sk, cs, de, pl, hu };

function getPath(obj: unknown, path: string): unknown {
  return path.split('.').reduce<unknown>((acc, part) => {
    if (acc === null || typeof acc !== 'object') return undefined;
    return (acc as Json)[part];
  }, obj);
}

const CHART_TYPES = ['table', 'bar', 'line', 'pie', 'area', 'stacked_bar'];

const REQUIRED_KEYS = [
  'reports.builder.detailsTitle',
  'reports.builder.nameLabel',
  'reports.builder.namePlaceholder',
  'reports.builder.descriptionLabel',
  'reports.builder.descriptionPlaceholder',
  'reports.builder.dataSourceLabel',
  'reports.builder.isPublicLabel',
  'reports.builder.fieldsTitle',
  'reports.builder.visualizationTitle',
  'reports.builder.preview',
  'reports.builder.loading',
  'reports.builder.cancel',
  'reports.builder.save',
  'reports.builder.saving',
  'reports.builder.errors.nameRequired',
  'reports.builder.errors.fieldsRequired',
  'reports.builder.errors.previewFieldsRequired',
  'reports.builder.errors.previewFailed',
  ...CHART_TYPES.map((c) => `reports.builder.chartTypes.${c}`),
];

/** Keys referenced via a template literal rather than a plain string. */
const DYNAMIC_KEYS = new Set(
  CHART_TYPES.filter((c) => c !== 'table').map((c) => `reports.builder.chartTypes.${c}`)
);

const FORBIDDEN_LITERALS = [
  'Report Details',
  'Monthly Revenue Report',
  'Make this report visible to other users',
  'Select Fields',
  'Preview Report',
  'Save Report',
  'Bar Chart',
  'Report name is required',
];

function reportsComponentsDir(): string {
  let dir = process.cwd();
  for (let i = 0; i < 6; i++) {
    const candidate = resolve(dir, 'src/features/reports/components');
    if (existsSync(candidate)) return candidate;
    const apps = resolve(dir, 'apps/ppt-web/src/features/reports/components');
    if (existsSync(apps)) return apps;
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  throw new Error(`could not locate src/features/reports/components from cwd ${process.cwd()}`);
}

describe('report builder i18n', () => {
  for (const [locale, bundle] of Object.entries(BUNDLES)) {
    it(`defines every reports.builder.* key in ${locale}.json`, () => {
      for (const path of REQUIRED_KEYS) {
        const value = getPath(bundle, path);
        expect(value, `${path} missing in ${locale}.json`).toBeTypeOf('string');
        expect((value as string).trim().length).toBeGreaterThan(0);
      }
    });
  }

  describe('source guard', () => {
    const source = readFileSync(resolve(reportsComponentsDir(), 'ReportBuilder.tsx'), 'utf8');

    it('uses react-i18next', () => {
      expect(source).toContain('useTranslation');
      expect(source).toMatch(/`reports\.builder\.chartTypes\.\$\{type\.value\}`/);
    });

    for (const key of REQUIRED_KEYS.filter((k) => !DYNAMIC_KEYS.has(k))) {
      it(`references t('${key}')`, () => {
        expect(source.includes(`'${key}'`)).toBe(true);
      });
    }

    for (const literal of FORBIDDEN_LITERALS) {
      it(`contains no hardcoded '${literal}'`, () => {
        expect(source.includes(literal)).toBe(false);
      });
    }
  });
});
