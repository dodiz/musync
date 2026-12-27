export function getMainContainer(): HTMLElement | null {
  return document.querySelector<HTMLElement>('.main-view');
}

export function getActiveListContainer(): HTMLElement | null {
  const active = document.activeElement as HTMLElement | null;
  const scoped = active?.closest<HTMLElement>('[data-kb-list]');
  if (scoped) return scoped;
  return getMainContainer();
}

export function getItems(container: ParentNode | null): HTMLElement[] {
  if (!container) return [];
  return Array.from(container.querySelectorAll<HTMLElement>('[data-kb-item]'));
}

export function focusRelativeItem(current: HTMLElement | null, delta: number): boolean {
  const container = current?.closest<HTMLElement>('[data-kb-list]') ?? getMainContainer();
  const items = getItems(container);
  if (items.length === 0) return false;

  const idx = current ? items.indexOf(current) : -1;
  const nextIdx =
    idx === -1 ? (delta > 0 ? 0 : items.length - 1) : Math.max(0, Math.min(items.length - 1, idx + delta));

  const target = items[nextIdx];
  target.focus({ preventScroll: false });
  target.scrollIntoView({ block: 'nearest' });
  return true;
}

export function focusEdgeItem(edge: 'first' | 'last', container?: ParentNode | null): boolean {
  const root = container ?? getActiveListContainer();
  const items = getItems(root);
  if (items.length === 0) return false;

  const target = edge === 'first' ? items[0] : items[items.length - 1];
  target.focus({ preventScroll: false });
  target.scrollIntoView({ block: 'nearest' });
  return true;
}

export function scrollActivePane(deltaY: number): boolean {
  const active = document.activeElement as HTMLElement | null;
  const panelScroll = active?.closest<HTMLElement>('[data-kb-scroll]');
  const scroller = panelScroll ?? getMainContainer();
  if (!scroller) return false;
  scroller.scrollBy({ top: deltaY, behavior: 'smooth' });
  return true;
}
