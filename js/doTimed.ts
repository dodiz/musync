export function doTimed<T>(_label: string, fn: () => T): T {
    return fn();
}

export async function doTimedAsync<T>(_label: string, fn: () => Promise<T>): Promise<T> {
    return await fn();
}
