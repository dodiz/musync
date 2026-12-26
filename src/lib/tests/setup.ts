import 'fake-indexeddb/auto';
import { mock } from 'bun:test';

// Mock Vite `?worker` import so modules importing metadata.js/taglib.ts can be unit-tested in Bun.
mock.module('../taglib.worker?worker', () => ({
    default: class MockWorker {},
}));

if (typeof globalThis.localStorage === 'undefined') {
    const store = new Map<string, string>();
    (globalThis as any).localStorage = {
        getItem: (k: string) => (store.has(k) ? (store.get(k) ?? null) : null),
        setItem: (k: string, v: string) => store.set(String(k), String(v)),
        removeItem: (k: string) => store.delete(String(k)),
        clear: () => store.clear(),
        key: (i: number) => Array.from(store.keys())[i] ?? null,
        get length() {
            return store.size;
        },
    };
}

if (typeof globalThis.document === 'undefined') {
    const attrs = new Map<string, string>();
    const classes = new Set<string>();
    (globalThis as any).document = {
        documentElement: {
            setAttribute: (k: string, v: string) => attrs.set(k, String(v)),
            getAttribute: (k: string) => attrs.get(k) ?? null,
            classList: {
                add: (c: string) => classes.add(c),
                remove: (c: string) => classes.delete(c),
                toggle: (c: string, force?: boolean) =>
                    (force ?? !classes.has(c)) ? classes.add(c) : classes.delete(c),
                contains: (c: string) => classes.has(c),
            },
            style: {
                setProperty: () => {},
            },
        },
        body: {
            style: {},
        },
    };
}
