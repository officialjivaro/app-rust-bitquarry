import { createMockBridge } from './mock';
import { createTauriBridge, runningInTauri } from './tauri';
import type { BitQuarryBridge } from './types';

export * from './dto';
export type * from './types';

let bridge: BitQuarryBridge | undefined;

export function getBridge(): BitQuarryBridge {
  bridge ??= runningInTauri() ? createTauriBridge() : createMockBridge();
  return bridge;
}
