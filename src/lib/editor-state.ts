import type { EditorTab } from './types';

export function updateTabContent(
  tabs: EditorTab[],
  path: string | null,
  content: string,
): EditorTab[] {
  const index = tabs.findIndex((tab) => tab.path === path);
  if (index < 0) return tabs;

  return tabs.map((tab, tabIndex) =>
    tabIndex === index
      ? {
          ...tab,
          content,
          dirty: content !== tab.savedContent,
          externalChange: false,
        }
      : tab,
  );
}
