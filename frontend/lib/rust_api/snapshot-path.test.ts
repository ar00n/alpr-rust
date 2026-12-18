import assert from 'node:assert/strict';
import test from 'node:test';
import { encodeSnapshotPath } from './snapshot-path.ts';

test('encodes uncertain snapshot filenames without changing other URLs', () => {
  assert.equal(
    encodeSnapshotPath('/api/snapshot/?3635FK_1797514000502_crop.webp'),
    '/api/snapshot/%3F3635FK_1797514000502_crop.webp',
  );
  assert.equal(
    encodeSnapshotPath('/api/snapshot/W3635FK_1797513960162_crop.webp'),
    '/api/snapshot/W3635FK_1797513960162_crop.webp',
  );
  assert.equal(encodeSnapshotPath('/api/history?page=1'), '/api/history?page=1');
});
