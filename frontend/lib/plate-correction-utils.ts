export function replaceCorrectionChar(chars: string[], index: number, value: string): string[] {
  if (index < 0 || index >= chars.length) return [...chars];
  const normalized = value.toUpperCase().replace(/[^A-Z0-9?]/g, '').slice(-1) || '?';
  const next = [...chars];
  next[index] = normalized;
  return next;
}
