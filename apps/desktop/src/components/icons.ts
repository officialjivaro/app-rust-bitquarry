export type IconName =
  | 'all'
  | 'active'
  | 'completed'
  | 'search'
  | 'file-plus'
  | 'magnet'
  | 'sun'
  | 'moon'
  | 'pause'
  | 'play'
  | 'x'
  | 'retry'
  | 'trash'
  | 'download'
  | 'upload'
  | 'peers'
  | 'folder'
  | 'file'
  | 'chevron-left'
  | 'chevron-right'
  | 'check'
  | 'alert';

export const ICON_PATHS: Record<IconName, string[]> = {
  all: ['M4 4h6v6H4z', 'M14 4h6v6h-6z', 'M4 14h6v6H4z', 'M14 14h6v6h-6z'],
  active: ['M12 3v4', 'M12 17v4', 'M3 12h4', 'M17 12h4', 'M5.64 5.64l2.83 2.83', 'M15.53 15.53l2.83 2.83', 'M18.36 5.64l-2.83 2.83', 'M8.47 15.53l-2.83 2.83'],
  completed: ['M20 6 9 17l-5-5'],
  search: ['m21 21-4.35-4.35', 'M11 19a8 8 0 1 1 0-16 8 8 0 0 1 0 16Z'],
  'file-plus': ['M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z', 'M14 2v6h6', 'M12 18v-6', 'M9 15h6'],
  magnet: ['M6 4v7a6 6 0 0 0 12 0V4', 'M6 8h4', 'M14 8h4'],
  sun: ['M12 4V2', 'M12 22v-2', 'm4.93 4.93-1.42-1.42', 'm20.49 20.49-1.42-1.42', 'M4 12H2', 'M22 12h-2', 'm4.93 19.07-1.42 1.42', 'm20.49 3.51-1.42 1.42', 'M17 12a5 5 0 1 1-10 0 5 5 0 0 1 10 0Z'],
  moon: ['M21 12.8A9 9 0 1 1 11.2 3 7 7 0 0 0 21 12.8Z'],
  pause: ['M8 5v14', 'M16 5v14'],
  play: ['m8 5 11 7-11 7z'],
  x: ['M18 6 6 18', 'm6 6 12 12'],
  retry: ['M20 6v6h-6', 'M4 18v-6h6', 'M18.5 9A7 7 0 0 0 6.2 6.2L4 8', 'M5.5 15A7 7 0 0 0 17.8 17.8L20 16'],
  trash: ['M3 6h18', 'M8 6V4h8v2', 'm19 6-1 15H6L5 6', 'M10 11v6', 'M14 11v6'],
  download: ['M12 3v12', 'm7 10 5 5 5-5', 'M5 21h14'],
  upload: ['M12 21V9', 'm17 14-5-5-5 5', 'M5 3h14'],
  peers: ['M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2', 'M9 11a4 4 0 1 0 0-8 4 4 0 0 0 0 8Z', 'M22 21v-2a4 4 0 0 0-3-3.87', 'M16 3.13a4 4 0 0 1 0 7.75'],
  folder: ['M3 5h6l2 2h10v12H3z'],
  file: ['M14 2H6a2 2 0 0 0-2 2v16h16V8z', 'M14 2v6h6'],
  'chevron-left': ['m15 18-6-6 6-6'],
  'chevron-right': ['m9 18 6-6-6-6'],
  check: ['m20 6-11 11-5-5'],
  alert: ['M12 3 2 21h20z', 'M12 9v4', 'M12 17h.01']
};
