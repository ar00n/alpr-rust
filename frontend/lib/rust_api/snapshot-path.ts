const SNAPSHOT_PATH_PREFIX = '/api/snapshot/';

/**
 * Encode a snapshot filename as one URL path segment.
 *
 * OCR uncertainty markers can contain `?`, which otherwise starts a query
 * string and truncates the filename before it reaches the backend.
 */
export function encodeSnapshotPath(url: string): string {
  if (!url.startsWith(SNAPSHOT_PATH_PREFIX)) {
    return url;
  }

  return `${SNAPSHOT_PATH_PREFIX}${encodeURIComponent(url.slice(SNAPSHOT_PATH_PREFIX.length))}`;
}
