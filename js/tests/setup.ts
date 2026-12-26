import 'fake-indexeddb/auto';
import { mock } from 'bun:test';

// Mock Vite `?worker` import so modules importing metadata.js/taglib.ts can be unit-tested in Bun.
mock.module('../taglib.worker?worker', () => ({
    default: class MockWorker {},
}));

if (typeof globalThis.localStorage === 'undefined') {
    const store = new Map();
    globalThis.localStorage = {
        getItem: (k) => (store.has(k) ? store.get(k) : null),
        setItem: (k, v) => store.set(String(k), String(v)),
        removeItem: (k) => store.delete(String(k)),
        clear: () => store.clear(),
        key: (i) => Array.from(store.keys())[i] ?? null,
        get length() {
            return store.size;
        },
    };
}

if (typeof globalThis.document === 'undefined') {
    const attrs = new Map();
    const classes = new Set();
    globalThis.document = {
        documentElement: {
            setAttribute: (k, v) => attrs.set(k, String(v)),
            getAttribute: (k) => attrs.get(k) ?? null,
            classList: {
                add: (c) => classes.add(c),
                remove: (c) => classes.delete(c),
                toggle: (c, force) => ((force ?? !classes.has(c)) ? classes.add(c) : classes.delete(c)),
                contains: (c) => classes.has(c),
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
