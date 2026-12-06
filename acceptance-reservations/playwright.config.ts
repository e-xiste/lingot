import { defineConfig } from '@playwright/test';
import { BASE_URL, JS_ENABLED } from './lib/env';

// Le groupe « volume » exige le grand jeu importé : il ne tourne que sur demande (VOLUME=1).
// Le groupe « slow » attend l'exécution automatique de la tâche planifiée en horloge réelle (SLOW=1).
const volume = process.env.VOLUME === '1';
const slow = process.env.SLOW === '1';

export default defineConfig({
  testDir: '.',
  testMatch: ['functional/**/*.spec.ts', 'security/**/*.spec.ts', 'volume/**/*.spec.ts', 'slow/**/*.spec.ts'],
  testIgnore: [...(volume ? [] : ['volume/**']), ...(slow ? [] : ['slow/**'])],
  globalSetup: './lib/global-setup.ts',
  globalTeardown: './lib/global-teardown.ts',
  // L'horloge de test et la boîte d'envoi valent pour l'application entière : un seul test à la fois.
  fullyParallel: false,
  workers: 1,
  retries: 0,
  forbidOnly: true,
  timeout: 60_000,
  expect: { timeout: 5_000 },
  outputDir: 'test-results/artifacts',
  reporter: [['list'], ['json', { outputFile: process.env.PW_JSON || 'test-results/playwright.json' }]],
  use: {
    baseURL: BASE_URL,
    browserName: 'chromium',
    headless: true,
    javaScriptEnabled: JS_ENABLED,
    actionTimeout: 5_000,
    navigationTimeout: 15_000,
    trace: 'off',
    screenshot: 'off',
    video: 'off',
  },
});
