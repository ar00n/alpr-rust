import assert from 'node:assert/strict';
import test from 'node:test';
import { isRecentDetection } from '../src/components/scan-overlay-utils.ts';

test('detects a new plate event within the animation window', () => {
  assert.equal(isRecentDetection(new Date(10_000).toISOString(), 10_500, 2_000), true);
});

test('does not animate stale or invalid plate events', () => {
  assert.equal(isRecentDetection(new Date(5_000).toISOString(), 10_500, 2_000), false);
  assert.equal(isRecentDetection('not-a-date', 10_500, 2_000), false);
});
