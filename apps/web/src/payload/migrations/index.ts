import * as migration_20261223_032437_initial from './20261223_032437_initial';
import * as migration_20261228_215509_website from './20261228_215509_website';

export const migrations = [
  {
    up: migration_20261223_032437_initial.up,
    down: migration_20261223_032437_initial.down,
    name: '20261223_032437_initial',
  },
  {
    up: migration_20261228_215509_website.up,
    down: migration_20261228_215509_website.down,
    name: '20261228_215509_website'
  },
];
