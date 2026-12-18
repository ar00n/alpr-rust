import assert from 'node:assert/strict';
import test from 'node:test';
import { replaceCorrectionChar } from './plate-correction-utils.ts';

test('keeps the fixed character slot when its value is cleared', () => {
  assert.deepEqual(replaceCorrectionChar(['B', '8', '6', '0'], 2, ''), ['B', '8', '?', '0']);
});

test('replaces a fixed character without changing the number of slots', () => {
  assert.deepEqual(replaceCorrectionChar(['B', '8', '?', '0'], 2, 'A'), ['B', '8', 'A', '0']);
});
