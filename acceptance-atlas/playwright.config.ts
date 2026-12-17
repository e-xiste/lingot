import fs from 'node:fs';
import { defineConfig } from '@playwright/test';
import { BASE_URL } from './lib/env';

// « volume » exige le grand jeu importé (VOLUME=1).
const volume = process.env.VOLUME === '1';
const chrome = process.env.CHROME || '/usr/bin/google-chrome';
const GROUPS = ['functional', 'components', 'a11y', 'weight', 'security', 'concurrence', 'volume'];

export default defineConfig({
  testDir: '.',
  testMatch: GROUPS.map((d) => `${d}/**/*.spec.ts`),
  testIgnore: volume ? [] : ['volume/**'],
  globalSetup: './lib/global-setup.ts',
  globalTeardown: './lib/global-teardown.ts',
  // Un seul test à la fois : les tests de concurrence jugent l'application seule sous leur propre charge.
  fullyParallel: false,
  workers: 1,
  retries: 0,
  forbidOnly: true,
  timeout: volume ? 180_000 : 90_000,
  expect: { timeout: 5_000 },
  outputDir: 'test-results/artifacts',
  reporter: [['list'], ['json', { outputFile: process.env.PW_JSON || 'test-results/playwright.json' }]],
  use: {
    baseURL: BASE_URL,
    browserName: 'chromium',
    headless: true,
    // À défaut de Chrome installé, celui de Playwright.
    launchOptions: fs.existsSync(chrome) ? { executablePath: chrome } : {},
    // Chaque test ouvre ses navigateurs par la fixture `visitor` (JavaScript coupé par défaut).
    javaScriptEnabled: false,
    actionTimeout: 10_000,
    navigationTimeout: 15_000,
    trace: 'off',
    screenshot: 'off',
    video: 'off',
  },
});
